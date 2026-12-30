//! File drops on the bar. OLE needs a synchronous answer, even while the message loop owns App.
use crate::jobs::{Link, Msg};
use crate::overlay::{Overlay, Side, Slot};
use crate::state::{Act, State, What};
use smooth_core::config::Island;
use smooth_core::{rect, Rect};
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_SHIFT, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Keep,
    Open(String),
    Store(String),
    Copy(String),
    Move(String),
}

pub fn only_files(files: &[String]) -> bool {
    !files.is_empty() && files.iter().all(|f| {
        let p = Path::new(f);
        p.is_absolute() && p.is_file()
    })
}

fn program(st: &State, id: &str, monitor: isize) -> Option<Action> {
    let open = st.windows_on(id, monitor).first().copied();
    let packaged = |s: &str| s.contains('!') && !Path::new(s).is_absolute();
    if packaged(id) {
        return Some(Action::Store(id.into()));
    }
    if let Some(w) = open.filter(|w| packaged(&w.aumid)) {
        return Some(Action::Store(w.aumid.clone()));
    }
    // Never pass an arbitrary file to Explorer (it would execute it) or a shell command.
    let exe = |s: &&str| {
        let p = Path::new(s);
        p.is_absolute() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe"))
            && !["explorer.exe", "ApplicationFrameHost.exe", "Update.exe"].iter()
                .any(|name| p.file_name().is_some_and(|f| f.eq_ignore_ascii_case(name)))
    };
    let target = st.app(id).map(|a| a.target.as_str());
    let pin = st.shortcuts.iter().find(|p| p.id == id || p.file == id).map(|p| p.program.as_str());
    [target, Some(id), pin].into_iter().flatten().find(exe)
        .or_else(|| open.map(|w| w.exe.as_str()).filter(exe))
        .map(|p| Action::Open(p.into()))
}

#[derive(Default)]
pub struct Map {
    enabled: bool,
    apps: Vec<(Rect, String, Option<Action>)>,
    folder: Option<(Rect, String, String)>,
    blocked: Vec<Rect>,
}

impl Map {
    #[cfg(test)]
    pub fn with_panel(panel: Rect) -> Self {
        Self { enabled: true, blocked: vec![panel], ..Self::default() }
    }

    pub fn new(s: &Overlay, st: &State, covered: bool) -> Self {
        let mut map = Self::default();
        map.enabled = !covered && s.side != Side::Gone;
        if !map.enabled || s.side != Side::Here {
            return map;
        }
        let desktop = |r: Rect| r.scale(s.scale).offset(s.m.x as f32, s.m.y as f32);
        // The narrow strip between the bar and its screen edge also belongs to the buttons.
        let button = |r: Rect| {
            let edge = s.to_the_edge(st, r);
            let (x, y) = (r.x.min(edge.x), r.y.min(edge.y));
            desktop(rect(x, y, r.right().max(edge.right()) - x, r.bottom().max(edge.bottom()) - y))
        };
        for slot in [Slot::Menu, Slot::Pop, Slot::Sheet] {
            // A hosted island is drawn on top of the panel that grew around it.
            if slot == Slot::Pop && s.hosted().is_some() {
                continue;
            }
            if let Some(f) = s.surface(slot) {
                map.blocked.push(desktop(f.rect));
            }
        }
        for (i, f) in &s.bar {
            if !matches!(f.what, What::Island(_)) {
                map.blocked.push(desktop(f.rect));
            } else if *i == Island::Apps {
                for p in f.page.order() {
                    let Some((spot, r)) = s.spot(Slot::Bar(*i), p) else { continue };
                    if let Act::App(id) = &spot.act {
                        map.apps.push((button(r), st.app_name(id), program(st, id, s.m.id)));
                    }
                }
            } else if *i == Island::Folder {
                let root = st.bar_folder_root();
                map.folder = Some((button(f.rect), st.folder_display_name(&root), root));
            }
        }
        map
    }

    pub fn at(&self, x: i32, y: i32, regular: bool, volume: Option<&str>, keys: MODIFIERKEYS_FLAGS, allowed: DROPEFFECT) -> Option<(Action, String)> {
        let here = |r: &Rect| r.contains(x as f32, y as f32);
        if !self.enabled { return None }
        // OLE already hit-tested the input window. Panels cover any buttons underneath.
        let keep = || allowed.contains(DROPEFFECT_COPY).then(|| (Action::Keep, String::new()));
        if self.blocked.iter().any(here) {
            return keep();
        }
        if let Some((_, name, app)) = self.apps.iter().rev().find(|a| here(&a.0)) {
            let action = app.as_ref()?;
            return (regular && allowed.contains(DROPEFFECT_COPY)).then(|| (action.clone(), name.clone()));
        }
        let Some((_, name, path)) = self.folder.as_ref().filter(|f| here(&f.0)) else { return keep() };
        let (ctrl, shift) = (keys.contains(MK_CONTROL), keys.contains(MK_SHIFT));
        if !regular || !Path::new(path).is_absolute() || keys.0 & MK_ALT != 0 || ctrl && shift {
            return None;
        }
        let same = volume.is_some_and(|v| drive(path).is_some_and(|d| d.eq_ignore_ascii_case(v)));
        let op = if shift || !ctrl && same && allowed.contains(DROPEFFECT_MOVE) {
            allowed.contains(DROPEFFECT_MOVE).then(|| Action::Move(path.clone()))
        } else {
            allowed.contains(DROPEFFECT_COPY).then(|| Action::Copy(path.clone()))
        };
        op.map(|a| (a, name.clone()))
    }
}

fn drive(path: &str) -> Option<&str> {
    Path::new(path).components().next()?.as_os_str().to_str()
}

pub fn volume(files: &[String]) -> Option<String> {
    let first = drive(files.first()?)?;
    files.iter().all(|f| drive(f).is_some_and(|v| v.eq_ignore_ascii_case(first))).then(|| first.into())
}

#[derive(Default)]
pub struct Hover {
    pub icon: Option<(isize, String)>,
    // Minimising a window puts it behind its siblings in Z order.
    recent: Vec<isize>,
}

impl Hover {
    pub fn activated(&mut self, h: isize) {
        self.recent.retain(|w| *w != h);
        self.recent.push(h);
    }
    pub fn retain(&mut self, owners: &HashMap<isize, String>) {
        self.recent.retain(|h| owners.contains_key(h));
    }
    pub fn window(&self, windows: &[isize], active: isize) -> Option<isize> {
        let last = self.recent.iter().rev().find(|h| windows.contains(h)).copied();
        smooth_core::tasks::to_show(windows, if windows.contains(&active) { active } else { last.unwrap_or(active) })
    }
}

/// Quote every argument as in CommandLineToArgvW, including the backslashes before a closing quote.
fn arguments(files: &[String]) -> String {
    let mut args = String::new();
    for path in files {
        if !args.is_empty() {
            args.push(' ');
        }
        args.push('"');
        let mut slashes = 0;
        for c in path.chars() {
            if c == '"' {
                args.extend(std::iter::repeat_n('\\', slashes + 1));
            }
            args.push(c);
            slashes = if c == '\\' { slashes + 1 } else { 0 };
        }
        args.extend(std::iter::repeat_n('\\', slashes));
        args.push('"');
    }
    args
}

fn perform(action: Action, files: &[String]) -> Result<()> {
    // A long drag can outlive a file. In particular, never move a directory now in its place.
    if !only_files(files) {
        return Err(E_FAIL.into());
    }
    unsafe {
        match action {
            Action::Keep => return Err(E_FAIL.into()), // Handled on the UI thread.
            Action::Open(exe) => {
                std::process::Command::new(exe).raw_arg(arguments(files)).spawn().map_err(|_| Error::from(E_FAIL))?;
            }
            Action::Store(id) => {
                let manager: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
                let ids: Vec<_> = files.iter().map(|p| ILCreateFromPathW(&HSTRING::from(p)) as *const Common::ITEMIDLIST).collect();
                let items = if ids.iter().any(|p| p.is_null()) { Err(Error::from(E_FAIL)) } else { SHCreateShellItemArrayFromIDLists(&ids) };
                ids.iter().filter(|p| !p.is_null()).for_each(|p| ILFree(Some(*p)));
                manager.ActivateForFile(&HSTRING::from(id), &items?, w!("open"))?;
            }
            Action::Copy(ref path) | Action::Move(ref path) => {
                let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
                // Keep Windows' conflict UI. No automatic replacement or silent overwrites.
                op.SetOperationFlags(FOF_ALLOWUNDO)?;
                let dest: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
                for file in files {
                    let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(file), None)?;
                    if matches!(action, Action::Move(_)) {
                        op.MoveItem(&item, &dest, None, None)?;
                    } else {
                        op.CopyItem(&item, &dest, None, None)?;
                    }
                }
                op.PerformOperations()?;
            }
        }
    }
    Ok(())
}

pub fn start(link: &Link, action: Action, files: Vec<String>) {
    let report = link.clone();
    // Shell file operations (including any questions Windows asks) need their own STA.
    let run = move || unsafe {
        let result = OleInitialize(None).and_then(|_| {
            let result = perform(action, &files);
            OleUninitialize();
            result
        });
        if result.is_err() {
            report.send(Msg::DropFailed);
        }
    };
    if std::thread::Builder::new().name("file drop".into()).spawn(run).is_err() {
        link.send(Msg::DropFailed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_empty_or_mixed_drops_instead_of_taking_only_part() {
        let file = std::env::current_exe().unwrap();
        let dir = file.parent().unwrap().to_string_lossy().into_owned();
        let file = file.to_string_lossy().into_owned();
        assert!(only_files(std::slice::from_ref(&file)));
        assert!(!only_files(&[]));
        assert!(!only_files(&["plain text".into()]));
        assert!(!only_files(&[file, dir]));
    }

    #[test]
    fn quotes_each_path_and_only_doubles_backslashes_at_quotes() {
        let paths = [r"C:\a.txt", r"D:\Мои файлы\фото 1.png", r"C:\tail\", r#"a"b"#, r#"a\"b"#].map(String::from);
        assert_eq!(arguments(&paths), r#""C:\a.txt" "D:\Мои файлы\фото 1.png" "C:\tail\\" "a\"b" "a\\\"b""#);
    }

    #[test]
    fn activation_prefers_the_last_used_window_even_when_minimized() {
        let mut hover = Hover::default();
        assert_eq!(hover.window(&[], 9), None);
        assert_eq!(hover.window(&[1, 2], 9), Some(1));
        for h in [2, 1, 2, 9] { hover.activated(h); }
        assert_eq!(hover.window(&[1, 2], 9), Some(2));
        assert_eq!(hover.window(&[1, 2], 1), Some(1));
        assert_eq!(hover.window(&[1], 9), Some(1));
        hover.retain(&HashMap::from([(1, "editor".into())]));
        assert_eq!(hover.window(&[1, 2], 9), Some(1));
    }

    #[test]
    fn app_and_folder_override_clipboard_and_respect_the_source() {
        let exe = Action::Open(r"C:\Editor.exe".into());
        let map = Map {
            enabled: true,
            apps: vec![(rect(-300., 80., 40., 40.), "Editor".into(), Some(exe.clone())), (rect(-260., 80., 40., 40.), "Unknown".into(), None)],
            folder: Some((rect(-200., 80., 80., 40.), "Pictures".into(), r"D:\Pictures".into())),
            blocked: vec![rect(-300., 80., 10., 40.)],
        };
        let both = DROPEFFECT_MOVE | DROPEFFECT_COPY;
        let none = MODIFIERKEYS_FLAGS(0);
        let at = |x, keys, allowed| map.at(x, 90, true, Some("d:"), keys, allowed).map(|a| a.0);
        assert_eq!(at(-280, none, both), Some(exe));
        assert_eq!(at(-280, none, DROPEFFECT_MOVE), None);
        assert_eq!(at(-240, none, both), None); // Unsupported program.
        for x in [-320, -299, -210, -120] {
            assert_eq!(at(x, none, both), Some(Action::Keep));
            assert_eq!(map.at(x, 90, false, None, none, both).unwrap().0, Action::Keep);
        }
        for x in [-280, -240, -160] {
            assert_eq!(map.at(x, 90, false, None, none, both), None);
        }
        assert!(matches!(at(-160, none, both), Some(Action::Move(_))));
        assert!(matches!(at(-160, MK_CONTROL, both), Some(Action::Copy(_))));
        assert!(matches!(at(-160, none, DROPEFFECT_COPY), Some(Action::Copy(_))));
        assert_eq!(at(-160, MK_CONTROL, DROPEFFECT_MOVE), None);
        assert_eq!(at(-160, MK_CONTROL | MK_SHIFT, both), None);
        assert!(matches!(map.at(-160, 90, true, Some("C:"), none, both), Some((Action::Copy(_), _))));
        assert!(matches!(map.at(-160, 90, true, Some("C:"), MK_SHIFT, both), Some((Action::Move(_), _))));
        assert_eq!(volume(&[r"C:\a".into(), r"D:\b".into()]), None);
        assert_eq!(volume(&[r"C:\a".into(), r"c:\b".into()]).as_deref(), Some("C:"));
    }
}
