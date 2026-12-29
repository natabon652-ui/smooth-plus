//! Right-click menus.
use crate::search;
use crate::state::*;
use crate::ui::*;
use crate::views::start;
use smooth_compose::painter::Shared;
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
}
const ROW: f32 = 34.0;
const GAP: f32 = 9.0;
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
fn items(st: &State, monitor: isize, m: &Menu) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: false });
    let bad = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: true });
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
        Menu::Folders(id) => {
            let all = start::pinned(st);
            let inside = start::folder_of(&all, id);
            let mut v = vec![Some(Item { glyph: QUESTION, label: tr("Which folder?").into(), act: Act::None, bad: false }), None];
            v.extend(start::folders(&all).into_iter().filter(|f| Some(*f) != inside).map(|f| i(g::FOLDER, f, Act::ToFolder(id.clone(), f.into()))));
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { glyph: QUESTION, label: question(st, id), act: Act::None, bad: false };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::Explorer | Menu::Quit | Menu::Unsaved => {
            // Here too the pointer is on the question first.
            let says = |glyph, label: &str| Some(Item { glyph, label: label.into(), act: Act::None, bad: false });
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
            let says = |glyph, label: String| Some(Item { glyph, label, act: Act::None, bad: false });
            let gone = name.clone();
            let delete = Act::Set(Rc::new(move |c| c.drop_theme(&gone)));
            vec![says(QUESTION, theme_question(name)), says(NOTE, tr("It cannot be brought back").into()), None, bad(g::DELETE, tr("Delete"), delete), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::Set(name) => {
            let says = |glyph, label: String| Some(Item { glyph, label, act: Act::None, bad: false });
            let gone = name.clone();
            let delete = Act::Set(Rc::new(move |c| c.drop_set(&gone)));
            vec![says(QUESTION, set_question(name)), says(NOTE, tr("The set cannot be brought back").into()), None, bad(g::DELETE, tr("Delete"), delete), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::RestoreSession => {
            let says = |glyph, label: String| Some(Item { glyph, label, act: Act::None, bad: false });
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
            let says = |glyph, label: &str| Some(Item { glyph, label: label.into(), act: Act::None, bad: false });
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
            let says = |glyph, label: &str| Some(Item { glyph, label: label.into(), act: Act::None, bad: false });
            vec![
                says(QUESTION, tr("Clear clipboard?")),
                says(NOTE, tr("Pinned items will stay")),
                None,
                bad(g::DELETE, tr("Clear everything"), Act::StashClear),
                i(g::CLOSE, tr("Cancel"), Act::None),
            ]
        }
        Menu::NotesClear => {
            let says = |glyph, label: &str| Some(Item { glyph, label: label.into(), act: Act::None, bad: false });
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
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))])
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

pub fn size(st: &State, sh: &Shared, ctx: Ctx, m: &Menu) -> (f32, f32) {
    let v = items(st, ctx.monitor, m);
    let w = v.iter().flatten().map(|i| sh.measure(&i.label, 13.0, if i.glyph == QUESTION { 600 } else { 400 }, None).0 - if matches!(i.glyph, QUESTION | NOTE) { 28.0 } else { 0.0 });
    let w = w.fold(120.0, f32::max).min(320.0);
    (w.ceil() + 68.0, v.iter().map(|i| if i.is_some() { ROW } else { GAP }).sum::<f32>() + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    let c = ui.c;
    let mut a = ui.p.area().inset(7.0, 7.0);
    for i in items(ui.st, ui.ctx.monitor, m) {
        let Some(i) = i else {
            let r = a.cut_top(GAP);
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        let r = a.cut_top(ROW);
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        if i.glyph == NOTE {
            ui.text(&i.label, r.inset(11.0, 0.0), 12.0, 400, c.dim);
            continue;
        }
        ui.spot(r, &i.label, 11.0, i.act);
        let mut q = r.inset(11.0, 0.0);
        let col = if i.bad { c.bad } else { c.text };
        ui.p.icon(i.glyph, q.cut_left(16.0), 14.0, if i.bad { c.bad } else { c.dim });
        q.cut_left(12.0);
        ui.text(&i.label, q, 13.0, 400, col);
    }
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
    fn bar_menus_pair_settings_and_refresh_once() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let st = State::new(Default::default(), look);
        for menu in [Menu::Bar, Menu::App("Notes".into()), Menu::Power, Menu::Tray(None, "icon".into()), Menu::Tray(Some(42), "icon".into())] {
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
}
