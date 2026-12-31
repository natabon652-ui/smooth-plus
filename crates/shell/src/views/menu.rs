//! Right-click menus.
use crate::search;
use crate::notes::{Action, Shelf};
use crate::state::*;
use crate::ui::*;
use crate::views::start;
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, StartMenuItem};
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::removal::{self, Remove};
use smooth_core::stash::StashKind;
use std::rc::Rc;

struct Item {
    glyph: char,
    label: String,
    act: Act,
    bad: bool,
    arrow: bool,
    disabled: bool,
    tip: Option<String>,
}
const ROW: f32 = 34.0;
const GAP: f32 = 9.0;
const PAD: f32 = 7.0;
/// Slightly denser rhythm for the Start right-click menu so all 19 rows fit on 800×600 screens.
const SYS_ROW: f32 = 26.0;
const SYS_GAP: f32 = 7.0;
const SYS_PAD: f32 = 6.0;
const SCROLL_GUTTER: f32 = 14.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';
/// And one below it that says what will happen.
const NOTE: char = '\u{1}';

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
}
pub fn bluetooth_question(st: &State, id: &str) -> String {
    let name = st.net.devices.iter().find(|d| d.id == id).map_or(id, |d| d.name.as_str());
    tr("Remove {}?").replace("{}", name)
}
pub(crate) fn bluetooth_sound_properties_url(endpoint_id: &str) -> String {
    format!("ms-settings:sound-properties?endpointId={}", smooth_core::search::encode(endpoint_id))
}
pub fn theme_question(name: &str) -> String {
    tr("Delete the theme {}?").replace("{}", name)
}
pub fn set_question(name: &str) -> String {
    tr("Delete the set {}?").replace("{}", name)
}
pub fn session_question(s: Session) -> &'static str {
    match s {
        Session::Lock => tr("Lock the computer?"),
        Session::Sleep => tr("Put the computer to sleep?"),
        Session::SignOut => tr("Sign out of Windows?"),
        Session::Restart => tr("Restart the computer?"),
        Session::ShutDown => tr("Shut down the computer?"),
    }
}
pub fn session_when(st: &State, at: i64) -> String {
    let day = smooth_core::date::Date::of(at);
    let today = st.today();
    let time = st.clock(smooth_core::date::minutes(at));
    let label = if day == today {
        tr("Today").to_owned()
    } else if day == today.add(-1) {
        tr("Yesterday").to_owned()
    } else {
        smooth_core::i18n::long_date(day)
    };
    format!("{label}, {time}")
}
/// Localised label for a Windows item in the Start right-click menu and its settings switches.
pub fn system_item_label(item: StartMenuItem, has_wt: bool) -> &'static str {
    match item {
        StartMenuItem::Desktop => tr("Desktop"),
        StartMenuItem::Power => tr("Shut down or sign out"),
        StartMenuItem::Run => tr("Run"),
        StartMenuItem::Search => tr("Find"),
        StartMenuItem::Explorer => tr("File Explorer"),
        StartMenuItem::Settings => tr("Windows Settings"),
        StartMenuItem::TaskManager => tr("Task Manager"),
        StartMenuItem::TerminalAdmin => if has_wt { tr("Terminal (Admin)") } else { tr("Windows PowerShell (Admin)") },
        StartMenuItem::Terminal => if has_wt { tr("Terminal") } else { tr("Windows PowerShell") },
        StartMenuItem::ComputerManagement => tr("Computer Management"),
        StartMenuItem::DiskManagement => tr("Disk Management"),
        StartMenuItem::NetworkConnections => tr("Network Connections"),
        StartMenuItem::DeviceManager => tr("Device Manager"),
        StartMenuItem::System => tr("System"),
        StartMenuItem::EventViewer => tr("Event Viewer"),
        StartMenuItem::PowerOptions => tr("Power Options"),
        StartMenuItem::InstalledApps => tr("Installed apps"),
    }
}

fn system_item(st: &State, item: StartMenuItem) -> Item {
    use smooth_platform::util::system_file;
    let label = system_item_label(item, st.has_wt).into();
    let (glyph, act, arrow) = match item {
        StartMenuItem::Desktop => (g::SCREEN, Act::ShowDesktop, false),
        StartMenuItem::Power => (g::POWER, Act::Open(What::Menu(Menu::Power)), true),
        StartMenuItem::Run => (g::PLAY, Act::RunDialog, false),
        StartMenuItem::Search => (g::SEARCH, Act::Open(What::Start), false),
        StartMenuItem::Explorer => (g::FOLDER, Act::Url("explorer.exe".into()), false),
        StartMenuItem::Settings => (g::SETTINGS, Act::Url("ms-settings:".into()), false),
        StartMenuItem::TaskManager => (g::SPEED, Act::Url("taskmgr.exe".into()), false),
        StartMenuItem::TerminalAdmin => {
            let exe = if st.has_wt { "wt.exe" } else { "powershell.exe" };
            (g::SHIELD, Act::Run(exe.into(), true), false)
        }
        StartMenuItem::Terminal => {
            let exe = if st.has_wt { "wt.exe" } else { "powershell.exe" };
            (g::CODE, Act::Run(exe.into(), false), false)
        }
        StartMenuItem::ComputerManagement => (g::SLIDERS, Act::Run(system_file("compmgmt.msc"), false), false),
        StartMenuItem::DiskManagement => (g::DISK, Act::Run(system_file("diskmgmt.msc"), false), false),
        StartMenuItem::NetworkConnections => (g::NETWORK, Act::Url("ms-settings:network".into()), false),
        StartMenuItem::DeviceManager => (g::DEVICE, Act::Run(system_file("devmgmt.msc"), false), false),
        StartMenuItem::System => (g::INFO, Act::Url("ms-settings:about".into()), false),
        StartMenuItem::EventViewer => (g::TEXT, Act::Run(system_file("eventvwr.msc"), false), false),
        StartMenuItem::PowerOptions => (g::BOLT, Act::Url("ms-settings:powersleep".into()), false),
        StartMenuItem::InstalledApps => (g::APPS, Act::Url("ms-settings:appsfeatures".into()), false),
    };
    Item { glyph, label, act, bad: false, arrow, disabled: false, tip: None }
}

fn items(st: &State, monitor: isize, m: &Menu) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: false, arrow: false, disabled: false, tip: None });
    let bad = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: true, arrow: false, disabled: false, tip: None });
    // In every menu that opens on the bar itself.
    let settings = || i(g::SETTINGS, tr("Settings of Smooth Plus"), Act::Open(What::Settings(Page::General)));
    let refresh = || i(g::DOWNLOAD, tr("Refresh the bar"), Act::Reload);
    match m {
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let windows = st.windows_on(id, monitor).len();
            let open = windows > 0;
            let game = id.starts_with("steam:");
            let mut v = vec![];
            if open && !game {
                v.push(i(g::ADD, tr("New window"), Act::NewWindow(id.clone())));
            } else if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::Launch(id.clone())));
            }
            if !game {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if windows > 1 {
                // The way to them without a mouse to hover with.
                v.push(i(g::APPS, tr("All windows"), Act::Windows(id.clone())));
            }
            v.push(None);
            v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            // A standalone executable supplies its own name and icon. A Steam URI needs the catalogue.
            if st.app(id).is_some() || (!game && id.contains(":\\") && id.to_ascii_lowercase().ends_with(".exe")) || start::is_pinned(st, id) {
                let (glyph, label, act) = search::start_pin(st, id);
                v.push(i(glyph, label, act));
            }
            v.push(if st.cfg.bar.icons.contains_key(id) { i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.clone())) } else { i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.clone())) });
            v.push(i(g::HIDE, tr("Hide from the bar"), Act::HideApp(id.clone())));
            if open {
                v.push(None);
                v.push(i(g::CLOSE, if windows > 1 { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
                // Explorer is also the desktop.
                if !id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
                    v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone())));
                }
            }
            v.extend([None, settings(), refresh()]);
            v
        }
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            let all = start::pinned(st);
            let inside = start::folder_of(&all, id);
            if start::folders(&all).iter().any(|f| Some(*f) != inside) {
                v.push(i(g::FOLDER, tr("Move to a folder…"), Act::Open(What::Menu(Menu::Folders(id.clone())))));
            }
            if inside.is_some() {
                v.push(i(g::SIGN_OUT, tr("Take out of the folder"), Act::FromFolder(id.clone())));
            }
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::StartFolder(name) => vec![
            i(g::FOLDER, tr("Open"), Act::Folder(Some(name.clone()))),
            i(g::EDIT, tr("Rename"), Act::RenameFolder(name.clone())),
            i(g::SIGN_OUT, tr("Ungroup folder"), Act::UngroupFolder(name.clone())),
        ],
        Menu::Folders(id) => {
            let all = start::pinned(st);
            let inside = start::folder_of(&all, id);
            let mut v = vec![Some(Item { glyph: QUESTION, label: tr("Which folder?").into(), act: Act::None, bad: false, arrow: false, disabled: false, tip: None }), None];
            v.extend(start::folders(&all).into_iter().filter(|f| Some(*f) != inside).map(|f| i(g::FOLDER, f, Act::ToFolder(id.clone(), f.into()))));
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { glyph: QUESTION, label: question(st, id), act: Act::None, bad: false, arrow: false, disabled: false, tip: None };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::Bluetooth(id) => {
            use smooth_platform::net::BtLink;
            let Some(d) = (!id.is_empty()).then(|| st.net.devices.iter().find(|d| d.id == *id)).flatten() else {
                return vec![];
            };
            let gray = |glyph, label: &str| {
                Some(Item { glyph, label: label.into(), act: Act::None, bad: false, arrow: false, disabled: true, tip: None })
            };
            let mut v = vec![];
            if d.audio {
                v.push(match d.link {
                    Some(BtLink::Connecting(_)) => gray(g::BLUETOOTH, tr("Connecting…")),
                    Some(BtLink::Disconnecting(_)) => gray(g::BLUETOOTH, tr("Disconnecting…")),
                    Some(BtLink::Removing(_)) => gray(g::BLUETOOTH, if d.connected { tr("Disconnect") } else { tr("Connect") }),
                    None | Some(BtLink::Failed | BtLink::RemoveFailed) => i(
                        g::BLUETOOTH,
                        if d.connected { tr("Disconnect") } else { tr("Connect") },
                        Act::BluetoothAudio(d.id.clone(), !d.connected),
                    ),
                });
                if d.connected {
                    if let Some(ep) = smooth_platform::audio::bt_endpoint(&st.sound.devices, &d.id) {
                        let here = !st.sound.device.is_empty() && st.sound.device.eq_ignore_ascii_case(&ep.id);
                        let glyph = if ep.headphones { g::HEADPHONES } else { g::SPEAKER };
                        if here {
                            v.push(gray(g::CHECK, tr("Sound plays here")));
                        } else if d.removing() {
                            v.push(gray(glyph, tr("Play sound here")));
                        } else {
                            v.push(i(glyph, tr("Play sound here"), Act::Output(ep.id.clone())));
                        }
                        if d.removing() {
                            v.push(gray(g::SETTINGS, tr("Sound properties")));
                        } else {
                            v.push(i(g::SETTINGS, tr("Sound properties"), Act::Url(bluetooth_sound_properties_url(&ep.id))));
                        }
                    }
                }
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            if d.removing() {
                v.push(gray(g::DELETE, tr("Removing…")));
            } else {
                v.push(bad(g::DELETE, tr("Remove device"), Act::Open(What::Menu(Menu::BluetoothForget(d.id.clone())))));
            }
            v
        }
        Menu::BluetoothForget(id) => {
            let Some(d) = (!id.is_empty()).then(|| st.net.devices.iter().find(|d| d.id == *id)).flatten() else {
                return vec![];
            };
            let says = |glyph, label: String| Some(Item { glyph, label, act: Act::None, bad: false, arrow: false, disabled: false, tip: None });
            let stops_now = d.connected && matches!(d.kind, smooth_core::devices::Kind::Keyboard | smooth_core::devices::Kind::Mouse);
            let note = if stops_now {
                tr("It will stop working at once; you will have to pair it again")
            } else {
                tr("You will have to pair it again to use it")
            };
            let yes_label = if smooth_core::i18n::russian() { tr("Delete") } else { tr("Remove") };
            let yes = if d.removing() {
                Some(Item { glyph: g::DELETE, label: tr("Removing…").into(), act: Act::None, bad: false, arrow: false, disabled: true, tip: None })
            } else {
                bad(g::DELETE, yes_label, Act::BluetoothRemove(d.id.clone()))
            };
            // The question comes first, right under the pointer, so a second click hits nothing.
            vec![
                says(QUESTION, bluetooth_question(st, id)),
                says(NOTE, note.into()),
                None,
                yes,
                i(g::CLOSE, tr("Cancel"), Act::None),
            ]
        }
        Menu::Explorer | Menu::Quit | Menu::Unsaved => {
            // Here too the pointer is on the question first.
            let says = |glyph, label: &str| Some(Item { glyph, label: label.into(), act: Act::None, bad: false, arrow: false, disabled: false, tip: None });
            if matches!(m, Menu::Unsaved) {
                return vec![
                    says(QUESTION, tr("Save the changes?")),
                    says(NOTE, tr("Otherwise the bar goes back to how it was")),
                    None,
                    i(g::CHECK, tr("Save"), Act::Leave(true)),
                    bad(g::RESTART, tr("Do not save"), Act::Leave(false)),
                    i(g::CLOSE, tr("Cancel"), Act::None),
                ];
            }
            let (ask, note, yes) = match m {
                Menu::Quit => (tr("Close the bar?"), tr("The usual Windows taskbar will come back"), bad(g::SIGN_OUT, tr("Quit"), Act::Quit)),
                _ => (tr("Restart Explorer?"), tr("Open folders will close"), bad(g::RESTART, tr("Restart it"), Act::RestartExplorer)),
            };
            vec![says(QUESTION, ask), says(NOTE, note), None, yes, i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::Theme(name) => {
            let says = |glyph, label: String| Some(Item { glyph, label, act: Act::None, bad: false, arrow: false, disabled: false, tip: None });
            let gone = name.clone();
            let delete = Act::Set(Rc::new(move |c| c.drop_theme(&gone)));
            vec![says(QUESTION, theme_question(name)), says(NOTE, tr("It cannot be brought back").into()), None, bad(g::DELETE, tr("Delete"), delete), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::Set(name) => {
            let says = |glyph, label: String| Some(Item { glyph, label, act: Act::None, bad: false, arrow: false, disabled: false, tip: None });
            let gone = name.clone();
            let delete = Act::Set(Rc::new(move |c| c.drop_set(&gone)));
            vec![says(QUESTION, set_question(name)), says(NOTE, tr("The set cannot be brought back").into()), None, bad(g::DELETE, tr("Delete"), delete), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::RestoreSession => {
            let says = |glyph, label: String| Some(Item { glyph, label, act: Act::None, bad: false, arrow: false, disabled: false, tip: None });
            let note = st.history.previous.as_ref().map_or_else(String::new, |p| {
                let count = smooth_core::i18n::plural(p.windows.len() as u64, "window", "windows", ["окно", "окна", "окон"]);
                format!("{} · {count}", session_when(st, p.at))
            });
            vec![
                says(QUESTION, tr("Restore previous windows?").into()),
                says(NOTE, note),
                None,
                i(g::RESTART, tr("Restore all"), Act::RestoreSession),
                i(g::WINDOW, tr("See list"), Act::Open(What::Settings(Page::Previous))),
                i(g::CLOSE, tr("Cancel"), Act::None),
            ]
        }
        Menu::Session(s) => {
            let says = |glyph, label: &str| Some(Item { glyph, label: label.into(), act: Act::None, bad: false, arrow: false, disabled: false, tip: None });
            let (note, yes) = match *s {
                Session::Lock => (tr("You will need to sign in again"), i(g::LOCK, tr("Lock"), Act::Session(Session::Lock))),
                Session::Sleep => (tr("Your open apps will stay as they are"), i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep))),
                Session::SignOut => (tr("All open apps will close"), bad(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut))),
                Session::Restart => (tr("All open apps will close"), bad(g::RESTART, tr("Restart"), Act::Session(Session::Restart))),
                Session::ShutDown => (tr("All open apps will close"), bad(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown))),
            };
            vec![says(QUESTION, session_question(*s)), says(NOTE, note), None, yes, i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::StashClear => {
            let says = |glyph, label: &str| Some(Item { glyph, label: label.into(), act: Act::None, bad: false, arrow: false, disabled: false, tip: None });
            vec![
                says(QUESTION, tr("Clear clipboard?")),
                says(NOTE, tr("Pinned items will stay")),
                None,
                bad(g::DELETE, tr("Clear everything"), Act::StashClear),
                i(g::CLOSE, tr("Cancel"), Act::None),
            ]
        }
        Menu::NotesBar => vec![i(g::ADD, tr("New note"), Act::Memo(Action::New)), None, settings(), refresh()],
        Menu::Book(id) => vec![
            i(g::EDIT, tr("Rename"), Act::Memo(Action::Name(Some(*id)))),
            bad(g::DELETE, tr("Delete"), st.memo_question(Menu::RemoveBook(*id))),
        ],
        Menu::Books(first) | Menu::DefaultBook(first) => {
            let choose = matches!(m, Menu::DefaultBook(_));
            let page = |at| Act::Open(What::Menu(if choose { Menu::DefaultBook(at) } else { Menu::Books(at) }));
            let mut rows = vec![];
            let count = |s| format!("{}   {}", crate::views::notes::label(st, s), crate::views::notes::count(st, s));
            if !choose {
                rows.push(i(g::NOTE, &count(Shelf::All), Act::Memo(Action::Browse(Shelf::All))));
            }
            if *first > 0 {
                rows.push(i(g::BACK, tr("Previous"), page(first.saturating_sub(4))));
            }
            for b in st.notebook.books.iter().skip(*first).take(4) {
                rows.push(if choose {
                    i(g::FOLDER, &b.name, Act::Memo(Action::DefaultBook(b.id)))
                } else {
                    i(g::FOLDER, &count(Shelf::Book(b.id)), Act::Memo(Action::Browse(Shelf::Book(b.id))))
                });
            }
            if *first + 4 < st.notebook.books.len() {
                rows.push(i(g::MORE, tr("Next"), page(first + 4)));
            }
            if !choose {
                if crate::views::notes::count(st, Shelf::Bin) > 0 {
                    rows.push(i(g::DELETE, &count(Shelf::Bin), Act::Memo(Action::Browse(Shelf::Bin))));
                }
                rows.push(i(g::ADD, tr("New notebook"), Act::Memo(Action::Name(None))));
            }
            rows
        }
        Menu::RemoveBook(_) | Menu::EraseNote(_) | Menu::EmptyBin => {
            let (why, label, action) = match *m {
                Menu::RemoveBook(id) => (tr("Its notes will move to the bin"), tr("Delete"), Action::DeleteBook(id)),
                Menu::EraseNote(id) => (tr("This cannot be undone"), tr("Delete permanently"), Action::Erase(id)),
                _ => (tr("This cannot be undone"), tr("Empty bin"), Action::Empty),
            };
            vec![i(QUESTION, &super::title(st, &What::Menu(m.clone())), Act::None),
                i(NOTE, why, Act::None), None, bad(g::DELETE, label, Act::Memo(action)), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::Remind(id) => {
            let at = |t| Act::Memo(Action::Remind(*id, Some(t)));
            let today = st.today();
            let mut rows = vec![i(g::BELL, tr("In an hour"), at(st.now + 3600))];
            if today.at(19 * 60) > st.now {
                rows.push(i(g::BELL, tr("Tonight at 19:00"), at(today.at(19 * 60))));
            }
            rows.push(i(g::BELL, tr("Tomorrow at 9:00"), at(today.add(1).at(540))));
            rows.push(i(g::EDIT, tr("Custom time…"), Act::Memo(Action::Custom)));
            if let Some(t) = st.memo(*id).and_then(|n| n.remind) {
                rows.push(None);
                rows.push(i(NOTE, &crate::views::notes::stamp(st, t), Act::None));
                rows.push(i(g::CLOSE, tr("Remove reminder"), Act::Memo(Action::Remind(*id, None))));
            }
            rows
        }
        Menu::NotesClear => {
            let says = |glyph, label: &str| Some(Item { glyph, label: label.into(), act: Act::None, bad: false, arrow: false, disabled: false, tip: None });
            vec![
                says(QUESTION, tr("Clear notifications?")),
                says(NOTE, tr("They also disappear from Windows notifications")),
                None,
                bad(g::DELETE, tr("Clear everything"), Act::NotesClear),
                i(g::CLOSE, tr("Cancel"), Act::None),
            ]
        }
        Menu::File(path) => {
            vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())), i(g::COPY, tr("Copy the path"), Act::Copy(path.clone()))]
        }
        Menu::Bar => {
            let lock = Act::Set(Rc::new(|c| c.bar.locked ^= true));
            let mut v = vec![];
            if st.trial {
                v.extend([i(g::CHECK, tr("Enable fully"), Act::EnableFull), None]);
            }
            if st.update.newer().is_some() {
                v.extend([i(g::DOWNLOAD, tr("Update Smooth"), Act::Open(What::Update)), None]);
            }
            if !st.history.previous_windows().is_empty() {
                let act = if st.cfg.confirm.restore { Act::Open(What::Menu(Menu::RestoreSession)) } else { Act::RestoreSession };
                v.push(i(g::RESTART, tr("Restore previous windows"), act));
            }
            let explorer = if st.cfg.confirm.explorer { Act::Open(What::Menu(Menu::Explorer)) } else { Act::RestartExplorer };
            let quit = if st.trial || !st.cfg.confirm.quit { Act::Quit } else { Act::Open(What::Menu(Menu::Quit)) };
            v.extend([
                if st.cfg.bar.locked { i(g::UNPIN, tr("Unlock the bar"), lock) } else { i(g::PIN, tr("Lock the bar"), lock) },
                None,
                i(g::SPEED, tr("Task Manager"), Act::Url("taskmgr.exe".into())),
                i(g::RESTART, tr("Restart Explorer"), explorer),
                None,
                i(g::CLOSE, tr("Quit"), quit),
                None,
                settings(),
                refresh(),
            ]);
            v
        }
        Menu::System => {
            let bottom = st.edge_on(monitor) == Edge::Bottom;
            let groups = if bottom {
                [StartMenuItem::GROUPS[2], StartMenuItem::GROUPS[1], StartMenuItem::GROUPS[0]]
            } else {
                StartMenuItem::GROUPS
            };
            let mut v = vec![];
            for group in groups {
                let visible: Vec<Item> = if bottom {
                    group.iter().rev().copied().filter(|&x| st.cfg.search.shows_start_menu(x)).map(|x| system_item(st, x)).collect()
                } else {
                    group.iter().copied().filter(|&x| st.cfg.search.shows_start_menu(x)).map(|x| system_item(st, x)).collect()
                };
                if !visible.is_empty() {
                    if !v.is_empty() {
                        v.push(None);
                    }
                    v.extend(visible.into_iter().map(Some));
                }
            }
            if !v.is_empty() {
                v.push(None);
            }
            v.push(settings());
            v.push(refresh());
            v
        }
        Menu::Power => vec![
            i(g::LOCK, tr("Lock"), st.session_act(Session::Lock)),
            i(g::MOON, tr("Sleep"), st.session_act(Session::Sleep)),
            i(g::SIGN_OUT, tr("Sign out"), st.session_act(Session::SignOut)),
            None,
            i(g::RESTART, tr("Restart"), st.session_act(Session::Restart)),
            i(g::POWER, tr("Shut down"), st.session_act(Session::ShutDown)),
            None,
            settings(),
            refresh(),
        ],
        Menu::Program(exe) => {
            let pids = smooth_platform::stats::pids_of(exe);
            let window = st.wins.iter().find(|w| pids.contains(&w.pid)).map(|w| w.hwnd);
            vec![
                i(g::WINDOW, tr("Open"), window.map_or_else(|| Act::Url(exe.clone()), Act::Window)),
                i(g::FOLDER, tr("Show in folder"), Act::Reveal(exe.clone())),
                i(g::SPEED, tr("Task Manager"), Act::Url("taskmgr.exe".into())),
                None,
                bad(g::STOP, tr("End task"), Act::EndProgram(exe.clone())),
            ]
        }
        Menu::Tray(pid, key) => {
            let (glyph, label) = if st.cfg.bar.tray_pins.contains(key) { (g::UNPIN, tr("Unpin from the bar")) } else { (g::PIN, tr("Pin to the bar")) };
            let mut rows = vec![i(glyph, label, super::quick::toggle_pin(key.clone()))];
            if let Some(pid) = pid {
                rows.push(bad(g::STOP, tr("End task"), Act::EndProcess(*pid)));
            }
            rows.extend([None, settings(), refresh()]);
            rows
        }
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let mut v = vec![
                i(g::PASTE, tr("Paste"), Act::Paste(*id)),
                i(g::COPY, tr("Copy"), Act::StashCopy(*id)),
                i(if x.pinned { g::UNPIN } else { g::PIN }, if x.pinned { tr("Unpin") } else { tr("Keep") }, Act::StashPin(*id)),
                None,
            ];
            match &x.kind {
                StashKind::Files(f) => {
                    if let Some(f) = f.first() {
                        v.push(i(g::WINDOW, tr("Open"), Act::Url(f.clone())));
                        v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())));
                    }
                }
                StashKind::Text(_) if x.link().is_some() => {
                    if let Some(l) = x.link() {
                        v.push(i(g::GLOBE, tr("Open link"), Act::Url(l.into())));
                        let fits = st.qr_for(x).is_some_and(|q| crate::views::clips::qr_fits_on(st, monitor, q.size));
                        if fits && st.qr_shown_for(*id) {
                            v.push(i(g::LINK, tr("Link"), Act::StashQr(*id)));
                        } else if fits {
                            v.push(i(g::QR, tr("QR code"), Act::StashQr(*id)));
                        } else {
                            v.push(Some(Item {
                                glyph: g::QR,
                                label: tr("QR code").into(),
                                act: Act::None,
                                bad: false,
                                arrow: false,
                                disabled: true,
                                tip: Some(tr("Link is too long").into()),
                            }));
                        }
                    }
                }
                StashKind::Image(p) => {
                    let busy = st.text_copy_busy(*id);
                    v.extend([
                        i(if busy { g::MORE } else { g::TEXT }, if busy { tr("Reading text…") } else { tr("Copy text") }, if busy { Act::None } else { Act::StashCopyText(*id) }),
                        i(g::WINDOW, tr("Open"), Act::Url(p.clone())),
                        i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())),
                        i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone())),
                    ])
                }
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            v.push(bad(g::DELETE, tr("Delete"), Act::StashDelete(*id)));
            v
        }
    }
}

fn metrics(m: &Menu) -> (f32, f32, f32) {
    match m {
        Menu::System => (SYS_ROW, SYS_GAP, SYS_PAD),
        _ => (ROW, GAP, PAD),
    }
}

fn content_height(v: &[Option<Item>], row: f32, gap: f32) -> f32 {
    v.iter().map(|i| if i.is_some() { row } else { gap }).sum::<f32>()
}

fn max_height(st: &State, ctx: Ctx) -> f32 {
    let edge = st.edge_on(ctx.monitor);
    let reserve = if edge.vertical() {
        2.0 * crate::layout::MARGIN
    } else {
        crate::layout::strip(ctx) + 7.0 + crate::layout::MARGIN
    };
    (ctx.h - reserve).max(120.0)
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, m: &Menu) -> (f32, f32) {
    let v = items(st, ctx.monitor, m);
    let (row, gap, pad) = metrics(m);
    let w = v.iter().flatten().map(|i| {
        sh.measure(&i.label, 13.0, if i.glyph == QUESTION { 600 } else { 400 }, None).0
            - if matches!(i.glyph, QUESTION | NOTE) { 28.0 } else { 0.0 }
            + if i.arrow { 18.0 } else { 0.0 }
    });
    let w = w.fold(120.0, f32::max).min(320.0);
    let total = content_height(&v, row, gap);
    let natural_h = total + pad * 2.0;
    let limit = max_height(st, ctx);
    if natural_h > limit {
        (w.ceil() + 68.0 + SCROLL_GUTTER, limit)
    } else {
        (w.ceil() + 68.0, natural_h)
    }
}

fn paint_rows(ui: &mut Ui, mut a: smooth_core::Rect, v: Vec<Option<Item>>, row: f32, gap: f32) {
    let c = ui.c;
    for i in v {
        let Some(i) = i else {
            let r = a.cut_top(gap);
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        let r = a.cut_top(row);
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        if i.glyph == NOTE {
            ui.text(&i.label, r.inset(11.0, 0.0), 12.0, 400, c.dim);
            continue;
        }
        let s = ui.spot(r, &i.label, 11.0, i.act);
        if i.disabled {
            s.glow = None;
        }
        if let Some(tip) = i.tip {
            s.tip = Some(tip);
        }
        if let Act::Memo(Action::Browse(Shelf::Book(id))) = s.act {
            s.alt = Act::Open(What::Menu(Menu::Book(id)));
        }
        let mut q = r.inset(11.0, 0.0);
        let col = if i.disabled { c.faint } else if i.bad { c.bad } else { c.text };
        let icon_col = if i.disabled { c.faint } else if i.bad { c.bad } else { c.dim };
        ui.p.icon(i.glyph, q.cut_left(16.0), 14.0, icon_col);
        q.cut_left(12.0);
        if i.arrow {
            ui.p.icon(g::RIGHT, q.cut_right(14.0), 11.0, c.dim);
            q.cut_right(4.0);
        }
        ui.text(&i.label, q, 13.0, 400, col);
    }
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    let (row, gap, pad) = metrics(m);
    let v = items(ui.st, ui.ctx.monitor, m);
    let total = content_height(&v, row, gap);
    let mut a = ui.p.area().inset(PAD, pad);
    if total > a.h + 0.5 {
        a.cut_right(SCROLL_GUTTER);
        ui.out.body = Some((a, total));
        return;
    }
    paint_rows(ui, a, v, row, gap);
}

pub fn body(ui: &mut Ui, m: &Menu) {
    let (row, gap, _) = metrics(m);
    let v = items(ui.st, ui.ctx.monitor, m);
    paint_rows(ui, ui.p.area(), v, row, gap);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_power_action_asks_for_confirmation_first() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        let power = items(&st, 0, &Menu::Power);
        for s in [Session::Lock, Session::Sleep, Session::SignOut, Session::Restart, Session::ShutDown] {
            // Never triggers Session directly from the power menu when confirmation is on.
            assert!(power.iter().flatten().all(|it| !matches!(&it.act, Act::Session(x) if *x == s)));
            // Opens the confirmation menu instead.
            assert!(power.iter().flatten().any(|it| matches!(&it.act, Act::Open(What::Menu(Menu::Session(x))) if *x == s)));
            // Confirmation menu starts with a non-clickable question, then offers the real action and Cancel.
            let ask = items(&st, 0, &Menu::Session(s));
            assert!(matches!(ask.first(), Some(Some(Item { glyph: QUESTION, act: Act::None, .. }))));
            assert!(ask.iter().flatten().any(|it| matches!(&it.act, Act::Session(x) if *x == s)));
            assert!(ask.iter().flatten().any(|it| matches!(&it.act, Act::None) && it.glyph == g::CLOSE));
        }

        // Turning off individual confirmations switches only those buttons to direct execution.
        st.cfg.confirm.lock = false;
        st.cfg.confirm.explorer = false;
        st.cfg.confirm.quit = false;
        let power = items(&st, 0, &Menu::Power);
        assert!(power.iter().flatten().any(|it| matches!(&it.act, Act::Session(Session::Lock))));
        assert!(power.iter().flatten().any(|it| matches!(&it.act, Act::Open(What::Menu(Menu::Session(Session::ShutDown))))));
        let bar = items(&st, 0, &Menu::Bar);
        assert!(bar.iter().flatten().any(|it| matches!(&it.act, Act::RestartExplorer)));
        assert!(bar.iter().flatten().any(|it| matches!(&it.act, Act::Quit)));
    }

    #[test]
    fn app_menu_start_pin_is_independent_of_the_bar() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        st.apps.push(smooth_platform::apps::App { id: "notes".into(), name: "Notes".into(), ..Default::default() });
        st.cfg.bar.pins = Some(vec!["other".into()]);
        for (id, pins, expected) in [
            ("notes", vec![], Some(true)),
            ("notes", vec!["notes"], Some(false)),
            ("notes", vec!["folder:Work|other|notes"], Some(false)),
            (r"C:\Tools\Notes.exe", vec![], Some(true)),
            ("steam://rungameid/42", vec![], None),
        ] {
            st.cfg.bar.start_pins = Some(pins.into_iter().map(String::from).collect());
            let rows = items(&st, 0, &Menu::App(id.into()));
            let mut acts = rows.iter().flatten().map(|item| &item.act);
            assert!(acts.any(|a| matches!(a, Act::Pin(key) if key == id)));
            let next = acts.next();
            match expected {
                Some(on) => assert!(matches!(next, Some(Act::StartPin(key, flag)) if key == id && *flag == on)),
                None => assert!(!matches!(next, Some(Act::StartPin(..)))),
            }
            assert_eq!(st.pins(), ["other"]);
        }
    }

    #[test]
    fn bar_menus_pair_settings_and_refresh_once() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let st = State::new(Default::default(), look);
        for menu in [Menu::Bar, Menu::System, Menu::App("Notes".into()), Menu::Power, Menu::Tray(None, "icon".into()), Menu::Tray(Some(42), "icon".into())] {
            let rows = items(&st, 0, &menu);
            let mut general = rows.iter().enumerate().filter_map(|(n, item)| {
                matches!(&item.as_ref()?.act, Act::Open(What::Settings(Page::General))).then_some(n)
            });
            let index = general.next().expect("Smooth Plus settings");
            assert_eq!(index + 2, rows.len(), "{menu:?}");
            assert!(index > 0 && rows[index - 1].is_none(), "{menu:?}");
            assert!(general.next().is_none(), "{menu:?}");
            assert_eq!(rows[index].as_ref().unwrap().label, tr("Settings of Smooth Plus"));
            assert!(matches!(rows.get(index + 1).and_then(Option::as_ref).map(|i| &i.act), Some(Act::Reload)));
            assert_eq!(rows.iter().flatten().filter(|i| matches!(i.act, Act::Reload)).count(), 1);
        }
    }

    #[test]
    fn settings_links_open_the_matching_tab() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let st = State::new(Default::default(), look);
        assert!(!items(&st, 0, &Menu::Bar).iter().flatten().any(|it| {
            matches!(&it.act, Act::Open(What::Settings(Page::Islands | Page::Windows)))
        }));
        for (menu, label, page) in [
            (Menu::Bar, tr("Settings of Smooth Plus"), Page::General),
            (Menu::RestoreSession, tr("See list"), Page::Previous),
        ] {
            assert!(items(&st, 0, &menu).iter().flatten().any(|it| {
                it.label == label && matches!(&it.act, Act::Open(What::Settings(target)) if *target == page)
            }), "{label}");
        }
    }

    #[test]
    fn stash_clear_asks_first_and_respects_toggle() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        assert!(matches!(st.stash_clear_act(), Act::Open(What::Menu(Menu::StashClear))));

        let ask = items(&st, 0, &Menu::StashClear);
        assert!(matches!(ask.first(), Some(Some(Item { glyph: QUESTION, act: Act::None, .. }))));
        assert!(ask.iter().flatten().any(|it| it.glyph == NOTE && matches!(&it.act, Act::None)));
        assert!(ask.iter().flatten().any(|it| matches!(&it.act, Act::StashClear) && it.bad));
        assert!(ask.iter().flatten().any(|it| matches!(&it.act, Act::None) && it.glyph == g::CLOSE));

        st.cfg.confirm.stash_clear = false;
        assert!(matches!(st.stash_clear_act(), Act::StashClear));
    }

    #[test]
    fn notes_clear_asks_first_and_respects_toggle() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        assert!(matches!(st.notes_clear_act(), Act::Open(What::Menu(Menu::NotesClear))));
        assert_eq!(crate::views::title(&st, &What::Menu(Menu::NotesClear)), tr("Clear notifications?"));

        let ask = items(&st, 0, &Menu::NotesClear);
        assert!(matches!(ask.first(), Some(Some(Item { glyph: QUESTION, act: Act::None, .. }))));
        assert!(ask.iter().flatten().any(|it| it.glyph == NOTE && matches!(&it.act, Act::None)));
        assert!(ask.iter().flatten().any(|it| matches!(&it.act, Act::NotesClear) && it.bad));
        assert!(ask.iter().flatten().any(|it| matches!(&it.act, Act::None) && it.glyph == g::CLOSE));

        for key in ["Clear notifications", "Clear notifications?", "They also disappear from Windows notifications"] {
            assert!(smooth_core::i18n::known(key), "missing translation for {key}");
        }

        st.cfg.confirm.notes_clear = false;
        assert!(matches!(st.notes_clear_act(), Act::NotesClear));
    }

    fn test_gfx() -> (windows::System::DispatcherQueueController, std::rc::Rc<smooth_compose::Gfx>) {
        use windows::Win32::System::WinRT::*;
        unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            let q = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })
            .unwrap();
            (q, smooth_compose::Gfx::new().unwrap())
        }
    }

    #[test]
    fn start_button_right_click_opens_system_menu_on_every_edge() {
        let (_q, gfx) = test_gfx();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        for edge in Edge::ALL {
            let mut st = State::new(Default::default(), look);
            st.cfg.bar.edge = *edge;
            let ctx = Ctx { apps: 4, monitor: 0, w: 1280.0, h: 720.0, zoom: 1.0 };
            let (w, h) = crate::views::bar::size(&st, &gfx.shared, ctx, smooth_core::config::Island::Apps);
            let mut spots = vec![];
            let _ = gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                let mut ui = Ui::new(p, &st, ctx);
                crate::views::bar::draw(&mut ui, smooth_core::config::Island::Apps);
                spots = ui.out.spots;
            });
            let start = spots.iter().find(|s| matches!(s.act, Act::Toggle(What::Start))).expect("Start spot");
            assert!(matches!(start.alt, Act::Open(What::Menu(Menu::System))), "{edge:?}");
        }
    }

    #[test]
    fn system_menu_order_commands_wt_and_translations() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        st.has_wt = true;

        // Top, Left and Right keep the exact canonical order; Bottom reverses the 17 Windows items while keeping Smooth Plus footer last.
        let top_ru = [
            "Рабочий стол",
            "Завершение работы или выход из системы",
            "Выполнить",
            "Найти",
            "Проводник",
            "Параметры",
            "Диспетчер задач",
            "Терминал (Администратор)",
            "Терминал",
            "Управление компьютером",
            "Управление дисками",
            "Сетевые подключения",
            "Диспетчер устройств",
            "Система",
            "Просмотр событий",
            "Управление электропитанием",
            "Установленные приложения",
        ];
        for (item, expected_ru) in StartMenuItem::ALL.iter().zip(top_ru) {
            let en = system_item_label(*item, true);
            assert!(smooth_core::i18n::known(en), "missing translation for {en}");
            assert_eq!(smooth_core::i18n::ru(en), Some(expected_ru), "{item:?}");
        }
        for edge in [Edge::Top, Edge::Left, Edge::Right] {
            st.cfg.bar.edge = edge;
            let rows = items(&st, 0, &Menu::System);
            let labels: Vec<&str> = rows.iter().flatten().map(|it| it.label.as_str()).collect();
            assert_eq!(labels.len(), 19, "{edge:?}");
            let expected: Vec<&str> = StartMenuItem::ALL.iter().map(|&x| system_item_label(x, true)).collect();
            assert_eq!(&labels[..17], expected.as_slice(), "{edge:?}");
            assert_eq!(labels[17], tr("Settings of Smooth Plus"));
            assert_eq!(labels[18], tr("Refresh the bar"));
        }
        st.cfg.bar.edge = Edge::Bottom;
        let bottom_rows = items(&st, 0, &Menu::System);
        let bottom_labels: Vec<&str> = bottom_rows.iter().flatten().map(|it| it.label.as_str()).collect();
        let mut expected_bottom: Vec<&str> = StartMenuItem::ALL.iter().map(|&x| system_item_label(x, true)).collect();
        expected_bottom.reverse();
        assert_eq!(&bottom_labels[..17], expected_bottom.as_slice());
        assert_eq!(bottom_labels[16], tr("Desktop"));
        assert_eq!(bottom_labels[17], tr("Settings of Smooth Plus"));
        assert_eq!(bottom_labels[18], tr("Refresh the bar"));

        // Verify commands with Windows Terminal installed.
        st.cfg.bar.edge = Edge::Top;
        let wt_rows: Vec<Item> = items(&st, 0, &Menu::System).into_iter().flatten().collect();
        assert!(matches!(wt_rows[0].act, Act::ShowDesktop));
        assert!(matches!(wt_rows[1].act, Act::Open(What::Menu(Menu::Power))) && wt_rows[1].arrow);
        assert!(matches!(wt_rows[2].act, Act::RunDialog));
        assert!(matches!(wt_rows[3].act, Act::Open(What::Start)));
        assert!(matches!(&wt_rows[4].act, Act::Url(u) if u == "explorer.exe"));
        assert!(matches!(&wt_rows[5].act, Act::Url(u) if u == "ms-settings:"));
        assert!(matches!(&wt_rows[6].act, Act::Url(u) if u == "taskmgr.exe"));
        assert!(matches!(&wt_rows[7].act, Act::Run(exe, true) if exe == "wt.exe"));
        assert!(matches!(&wt_rows[8].act, Act::Run(exe, false) if exe == "wt.exe"));
        for (idx, msc) in [(9, "compmgmt.msc"), (10, "diskmgmt.msc"), (12, "devmgmt.msc"), (14, "eventvwr.msc")] {
            match &wt_rows[idx].act {
                Act::Run(path, false) => {
                    assert!(std::path::Path::new(path).is_absolute(), "{msc}: {path}");
                    assert!(path.to_ascii_lowercase().ends_with(msc), "{msc}: {path}");
                }
                _ => panic!("expected absolute .msc path for {msc}"),
            }
        }
        assert!(matches!(&wt_rows[11].act, Act::Url(u) if u == "ms-settings:network"));
        assert!(matches!(&wt_rows[13].act, Act::Url(u) if u == "ms-settings:about"));
        assert!(matches!(&wt_rows[15].act, Act::Url(u) if u == "ms-settings:powersleep"));
        assert!(matches!(&wt_rows[16].act, Act::Url(u) if u == "ms-settings:appsfeatures"));

        // Verify fallback to Windows PowerShell when wt.exe is absent.
        st.has_wt = false;
        let ps_rows: Vec<Item> = items(&st, 0, &Menu::System).into_iter().flatten().collect();
        assert_eq!(ps_rows[7].label, tr("Windows PowerShell (Admin)"));
        assert_eq!(ps_rows[8].label, tr("Windows PowerShell"));
        assert_eq!(smooth_core::i18n::ru("Windows PowerShell (Admin)"), Some("Windows PowerShell (Администратор)"));
        assert_eq!(smooth_core::i18n::ru("Windows PowerShell"), Some("Windows PowerShell"));
        assert!(matches!(&ps_rows[7].act, Act::Run(exe, true) if exe == "powershell.exe"));
        assert!(matches!(&ps_rows[8].act, Act::Run(exe, false) if exe == "powershell.exe"));
    }

    #[test]
    fn system_menu_never_has_double_or_edge_separators_for_any_hidden_groups() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        for edge in [Edge::Top, Edge::Bottom] {
            for mask in 0u8..8 {
                let mut st = State::new(Default::default(), look);
                st.cfg.bar.edge = edge;
                for (g_idx, group) in StartMenuItem::GROUPS.iter().enumerate() {
                    if (mask >> g_idx) & 1 == 1 {
                        for &item in *group {
                            st.cfg.search.set_start_menu(item, false);
                        }
                    }
                }
                let rows = items(&st, 0, &Menu::System);
                assert!(!rows.is_empty());
                assert!(rows.first().unwrap().is_some(), "leading separator for {edge:?} mask={mask:#b}");
                assert!(rows.last().unwrap().is_some(), "trailing separator for {edge:?} mask={mask:#b}");
                assert!(!rows.windows(2).any(|w| w[0].is_none() && w[1].is_none()), "double separator for {edge:?} mask={mask:#b}");
                let n = rows.len();
                assert!(matches!(rows[n - 2].as_ref().map(|i| &i.act), Some(Act::Open(What::Settings(Page::General)))));
                assert!(matches!(rows[n - 1].as_ref().map(|i| &i.act), Some(Act::Reload)));
                if mask == 0b111 {
                    assert_eq!(rows.len(), 2, "all Windows items hidden leaves only Settings and Refresh");
                } else {
                    assert!(rows[n - 3].is_none(), "footer separator present when Windows items exist");
                }
            }
        }
    }

    #[test]
    fn start_folder_menu_offers_open_rename_and_ungroup_with_translations() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let st = State::new(Default::default(), look);
        let rows: Vec<Item> = items(&st, 0, &Menu::StartFolder("Work".into())).into_iter().flatten().collect();
        assert_eq!(rows.len(), 3);
        assert!(matches!(&rows[0].act, Act::Folder(Some(n)) if n == "Work"));
        assert!(matches!(&rows[1].act, Act::RenameFolder(n) if n == "Work"));
        assert!(matches!(&rows[2].act, Act::UngroupFolder(n) if n == "Work"));
        for key in ["Folder", "Open", "Rename", "Ungroup folder", "Folder name", "This name is taken", "Name cannot contain |"] {
            assert!(smooth_core::i18n::known(key), "missing translation for {key}");
            let ru = smooth_core::i18n::ru(key).unwrap();
            assert!(!ru.to_lowercase().contains("пилюл") && !ru.to_lowercase().contains("копилк"), "forbidden word in {ru}");
        }
    }

    #[test]
    fn system_menu_fits_on_800x600_on_every_edge_and_scales_with_scroll() {
        let (_q, gfx) = test_gfx();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        for edge in Edge::ALL {
            for (w, h, zoom) in [(800.0, 600.0, 1.0), (533.3, 400.0, 1.0), (800.0, 600.0, 1.5)] {
                let mut st = State::new(Default::default(), look);
                st.cfg.bar.edge = *edge;
                st.has_wt = true;
                let mut ctx = Ctx { apps: 4, monitor: 0, w, h, zoom };
                let islands = crate::layout::islands(&st, &gfx.shared, &mut ctx, None);
                let apps_rect = islands.iter().find(|(i, _)| *i == smooth_core::config::Island::Apps).unwrap().1;
                let start_btn = rect(apps_rect.x + 5.0, apps_rect.y + 4.0, 36.0 * zoom, 32.0 * zoom);
                let sz = size(&st, &gfx.shared, ctx, &Menu::System);
                let placed = crate::layout::by_button(&st, ctx, start_btn, sz, 7.0);
                assert!(
                    placed.x >= crate::layout::MARGIN - 0.5
                        && placed.y >= crate::layout::MARGIN - 0.5
                        && placed.right() <= w - crate::layout::MARGIN + 0.5
                        && placed.bottom() <= h - crate::layout::MARGIN + 0.5,
                    "{edge:?} {w}x{h} z={zoom}: {placed:?}"
                );
                // When the screen is too short for all 19 rows, draw() delegates to scrollable body so nothing clips.
                let mut body = None;
                let mut chrome_spots = 0;
                let _ = gfx.offscreen(placed.w.ceil() as u32, placed.h.ceil() as u32, 1.0, |p| {
                    let mut ui = Ui::new(p, &st, ctx);
                    draw(&mut ui, &Menu::System);
                    body = ui.out.body;
                    chrome_spots = ui.out.spots.len();
                });
                if h <= 400.0 || (!edge.vertical() && zoom > 1.2) {
                    let (area, total) = body.expect("scrollable body on short screen");
                    assert!(total > area.h);
                } else {
                    assert!(body.is_none() && chrome_spots == 19, "{edge:?} {w}x{h}: body={body:?} spots={chrome_spots}");
                }
            }
        }
    }

    #[test]
    fn stash_menu_offers_copy_text_for_images_only_and_guards_busy() {
        use smooth_core::stash::Picture;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        st.stash.push(StashKind::Text("hello".into()), 1, None);
        let text_id = st.stash.items[0].id;
        st.stash.push(StashKind::Image(r"C:\stash\pic.png".into()), 2, Some(Picture { w: 100, h: 80, bytes: 500, shot: false }));
        let pic_id = st.stash.items[0].id;

        assert!(!items(&st, 0, &Menu::Stash(text_id)).iter().flatten().any(|it| matches!(it.act, Act::StashCopyText(_))));
        let pic_rows: Vec<Item> = items(&st, 0, &Menu::Stash(pic_id)).into_iter().flatten().collect();
        assert!(pic_rows.iter().any(|it| it.label == tr("Copy text") && matches!(it.act, Act::StashCopyText(x) if x == pic_id)));

        st.text_copy = Some(crate::jobs::ocr::TextCopy::preview(pic_id, crate::jobs::ocr::TextStage::Busy));
        let busy_rows: Vec<Item> = items(&st, 0, &Menu::Stash(pic_id)).into_iter().flatten().collect();
        assert!(!busy_rows.iter().any(|it| matches!(it.act, Act::StashCopyText(_))));
        assert!(busy_rows.iter().any(|it| it.label == tr("Reading text…") && matches!(it.act, Act::None)));

        for key in ["Copy text", "Reading text…", "Copied", "No text found", "You already copied something else", "No recognition language in Windows", "Could not read text"] {
            assert!(smooth_core::i18n::known(key), "missing translation for {key}");
            let ru = smooth_core::i18n::ru(key).unwrap();
            assert!(!ru.to_lowercase().contains("пилюл") && !ru.to_lowercase().contains("копилк"), "forbidden word in {ru}");
        }
    }

    #[test]
    fn stash_menu_offers_qr_for_links_and_disables_too_long_links() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        st.stash.push(StashKind::Text("plain text".into()), 1, None);
        let text_id = st.stash.items[0].id;
        st.stash.push(StashKind::Text("https://www.rust-lang.org/learn".into()), 2, None);
        let link_id = st.stash.items[0].id;
        st.stash.push(StashKind::Text(format!("https://example.com/{}", "a".repeat(1300))), 3, None);
        let long_id = st.stash.items[0].id;

        assert!(!items(&st, 0, &Menu::Stash(text_id)).iter().flatten().any(|it| matches!(it.act, Act::StashQr(_)) || it.label == tr("QR code")));

        let link_rows: Vec<Item> = items(&st, 0, &Menu::Stash(link_id)).into_iter().flatten().collect();
        assert!(link_rows.iter().any(|it| it.label == tr("QR code") && !it.disabled && matches!(it.act, Act::StashQr(x) if x == link_id)));

        st.clips = vec![link_id];
        st.selected = 0;
        st.qr_item = Some(link_id);
        let active_rows: Vec<Item> = items(&st, 0, &Menu::Stash(link_id)).into_iter().flatten().collect();
        assert!(active_rows.iter().any(|it| it.label == tr("Link") && !it.disabled && matches!(it.act, Act::StashQr(x) if x == link_id)));

        let long_rows: Vec<Item> = items(&st, 0, &Menu::Stash(long_id)).into_iter().flatten().collect();
        let long_qr = long_rows.iter().find(|it| it.label == tr("QR code")).expect("pale QR item");
        assert!(long_qr.disabled);
        assert!(matches!(long_qr.act, Act::None));
        assert_eq!(long_qr.tip.as_deref(), Some(tr("Link is too long")));
    }

    #[test]
    fn bluetooth_menu_items_match_kind_and_state_and_always_ask_before_removal() {
        use smooth_core::devices::Kind as K;
        use smooth_core::i18n::set_russian_here;
        use smooth_platform::audio::{AudioRole, Device as AudioDevice};
        use smooth_platform::net::{Bluetooth, BtLink};
        struct LangGuard;
        impl Drop for LangGuard {
            fn drop(&mut self) {
                set_russian_here(None);
            }
        }
        let _lang = LangGuard;
        set_russian_here(Some(false));

        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        let a2dp_id = "{0.0.0.00000000}.{aaaa1111-2222-3333-4444-555566667777}";
        let hfp_id = "{0.0.0.00000000}.{bbbb1111-2222-3333-4444-555566667777}";
        let dev_id = "{11111111-2222-3333-4444-555566667777}";
        let other_id = "{99999999-2222-3333-4444-555566667777}";
        st.net.devices = vec![
            Bluetooth { id: dev_id.into(), name: "WH-1000XM5".into(), audio: true, connected: true, kind: K::Headphones, ..Default::default() },
            Bluetooth { id: "idle-audio".into(), name: "AirPods".into(), audio: true, connected: false, kind: K::Headphones, ..Default::default() },
            Bluetooth { id: "busy-audio".into(), name: "Buds".into(), audio: true, connected: false, link: Some(BtLink::Connecting(1)), kind: K::Headphones, ..Default::default() },
            Bluetooth { id: "disc-audio".into(), name: "JBL".into(), audio: true, connected: true, link: Some(BtLink::Disconnecting(2)), kind: K::Other, ..Default::default() },
            Bluetooth { id: "no-ep-audio".into(), name: "Speaker".into(), audio: true, connected: true, kind: K::Other, ..Default::default() },
            Bluetooth { id: "kbd-on".into(), name: "Magic Keyboard".into(), audio: false, connected: true, kind: K::Keyboard, ..Default::default() },
            Bluetooth { id: "mouse-off".into(), name: "MX Master".into(), audio: false, connected: false, kind: K::Mouse, ..Default::default() },
            Bluetooth { id: "phone".into(), name: "Pixel".into(), audio: false, connected: false, kind: K::Other, ..Default::default() },
            Bluetooth { id: String::new(), name: "Nameless".into(), audio: false, connected: false, kind: K::Other, ..Default::default() },
        ];
        // Active render endpoints: Hands-Free appears first, Stereo (A2DP) second; same-name different container must be ignored for no-ep-audio.
        st.sound.devices = vec![
            AudioDevice { id: hfp_id.into(), name: "WH-1000XM5 Hands-Free".into(), headphones: true, container: dev_id.into(), role: AudioRole::HandsFree },
            AudioDevice { id: a2dp_id.into(), name: "WH-1000XM5 Stereo".into(), headphones: true, container: dev_id.into(), role: AudioRole::Stereo },
            AudioDevice { id: "wrong".into(), name: "Speaker".into(), headphones: false, container: other_id.into(), role: AudioRole::Stereo },
        ];
        st.sound.device = "other-output".into();

        // Connected audio with active render endpoint (not current output): all 4 sections + percent-encoded URL braces.
        let m = items(&st, 0, &Menu::Bluetooth(dev_id.into()));
        let rows: Vec<_> = m.iter().flatten().collect();
        assert_eq!(rows.len(), 4);
        assert!(matches!(rows[0], it if it.label == tr("Disconnect") && !it.disabled && matches!(&it.act, Act::BluetoothAudio(x, false) if x == dev_id)));
        assert!(matches!(rows[1], it if it.label == tr("Play sound here") && !it.disabled && matches!(&it.act, Act::Output(ep) if ep == a2dp_id)));
        assert!(matches!(rows[2], it if it.label == tr("Sound properties") && matches!(&it.act, Act::Url(u) if u.contains("%7B") && u.contains("%7D") && !u.contains('{') && u == &bluetooth_sound_properties_url(a2dp_id))));
        assert!(m[3].is_none(), "separator before Remove device");
        assert!(matches!(rows[3], it if it.bad && it.label == tr("Remove device") && matches!(&it.act, Act::Open(What::Menu(Menu::BluetoothForget(x))) if x == dev_id)));

        // Already the active output -> check mark, disabled, "Sound plays here".
        st.sound.device = a2dp_id.into();
        let active: Vec<_> = items(&st, 0, &Menu::Bluetooth(dev_id.into())).into_iter().flatten().collect();
        assert!(matches!(&active[1], it if it.glyph == g::CHECK && it.disabled && it.label == tr("Sound plays here") && matches!(&it.act, Act::None)));

        // Disconnected audio: Connect + sep + Remove device.
        let disc = items(&st, 0, &Menu::Bluetooth("idle-audio".into()));
        let d_rows: Vec<_> = disc.iter().flatten().collect();
        assert_eq!(d_rows.len(), 2);
        assert!(disc[1].is_none());
        assert!(matches!(&d_rows[0].act, Act::BluetoothAudio(x, true) if x == "idle-audio"));
        assert!(matches!(&d_rows[1].act, Act::Open(What::Menu(Menu::BluetoothForget(x))) if x == "idle-audio"));

        // Busy connecting/disconnecting: item is disabled and reads "Connecting…" / "Disconnecting…".
        let conn: Vec<_> = items(&st, 0, &Menu::Bluetooth("busy-audio".into())).into_iter().flatten().collect();
        assert!(conn[0].disabled && conn[0].label == tr("Connecting…") && matches!(&conn[0].act, Act::None));
        let disconn: Vec<_> = items(&st, 0, &Menu::Bluetooth("disc-audio".into())).into_iter().flatten().collect();
        assert!(disconn[0].disabled && disconn[0].label == tr("Disconnecting…") && matches!(&disconn[0].act, Act::None));

        // Connected audio with NO matching container endpoint: no Play sound here, no Sound properties, no match by name.
        let no_ep: Vec<_> = items(&st, 0, &Menu::Bluetooth("no-ep-audio".into())).into_iter().flatten().collect();
        assert_eq!(no_ep.len(), 2);

        // Non-audio devices (keyboard, mouse, phone): only Remove device, no leading separator.
        for non_audio in ["kbd-on", "mouse-off", "phone"] {
            let list = items(&st, 0, &Menu::Bluetooth(non_audio.into()));
            assert_eq!(list.len(), 1, "{non_audio}");
            let it = list[0].as_ref().unwrap();
            assert!(it.bad && it.label == tr("Remove device"));
            assert!(matches!(&it.act, Act::Open(What::Menu(Menu::BluetoothForget(x))) if x == non_audio));
        }

        // Empty id yields no menu items.
        assert!(items(&st, 0, &Menu::Bluetooth(String::new())).is_empty());

        // Nothing in Menu::Bluetooth ever fires Act::BluetoothRemove directly; confirmation comes first.
        for d in &st.net.devices {
            let menu_rows = items(&st, 0, &Menu::Bluetooth(d.id.clone()));
            assert!(menu_rows.iter().flatten().all(|it| !matches!(&it.act, Act::BluetoothRemove(_))));
        }

        // Menu::BluetoothForget: question first under pointer, warning note for connected keyboard/mouse vs normal note, only Remove fires Act::BluetoothRemove.
        let forget_hp = items(&st, 0, &Menu::BluetoothForget(dev_id.into()));
        assert!(matches!(&forget_hp[0], Some(it) if it.glyph == QUESTION && matches!(&it.act, Act::None) && it.label.contains("WH-1000XM5")));
        assert!(matches!(&forget_hp[1], Some(it) if it.glyph == NOTE && matches!(&it.act, Act::None) && it.label == tr("You will have to pair it again to use it")));
        assert!(forget_hp[2].is_none());
        let yes_hp = forget_hp[3].as_ref().unwrap();
        assert!(yes_hp.bad && matches!(&yes_hp.act, Act::BluetoothRemove(x) if x == dev_id));
        let cancel_hp = forget_hp[4].as_ref().unwrap();
        assert_eq!(cancel_hp.glyph, g::CLOSE);
        assert!(matches!(&cancel_hp.act, Act::None));
        assert_eq!(forget_hp.iter().flatten().filter(|it| matches!(&it.act, Act::BluetoothRemove(_))).count(), 1);

        let forget_kbd = items(&st, 0, &Menu::BluetoothForget("kbd-on".into()));
        assert_eq!(forget_kbd[1].as_ref().unwrap().label, tr("It will stop working at once; you will have to pair it again"));
        let forget_mouse_off = items(&st, 0, &Menu::BluetoothForget("mouse-off".into()));
        assert_eq!(forget_mouse_off[1].as_ref().unwrap().label, tr("You will have to pair it again to use it"));

        for key in [
            "Play sound here",
            "Sound plays here",
            "Sound properties",
            "Remove device",
            "Removing…",
            "Could not remove",
            "Remove {}?",
            "You will have to pair it again to use it",
            "It will stop working at once; you will have to pair it again",
        ] {
            assert!(smooth_core::i18n::known(key), "missing translation for {key}");
            let ru = smooth_core::i18n::ru(key).unwrap();
            assert!(!ru.to_lowercase().contains("пилюл") && !ru.to_lowercase().contains("копилк"), "forbidden word in {ru}");
        }
    }
}
