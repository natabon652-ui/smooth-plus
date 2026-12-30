//! Everything written outside the data folder: starting with Windows, the installed copy, and
//! the connection to Claude Code. All of it belongs to the current user and can be undone.
use crate::win::{call, Call};
use smooth_core::i18n::tr;
use smooth_core::store::write_atomic;
use smooth_core::APP;
use smooth_platform::{apps, taskbar, util};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::core::{w, Error, HSTRING};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::*;

type Done = windows::core::Result<()>;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Task Manager's switch for it.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const REMOVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Smooth";

fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
fn wrong(m: impl std::fmt::Display) -> Error {
    Error::new(E_FAIL, m.to_string())
}

pub fn autostart() -> bool {
    let off = util::reg_bytes(HKEY_CURRENT_USER, APPROVED, APP).is_some_and(|b| b.first().is_some_and(|b| b & 1 != 0));
    !off && util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some()
}
/// Tells a start with Windows from one by hand: only the latter asks a running bar for its settings.
pub const AT_LOGON: &str = "--autostart";
fn run_line(exe: &Path) -> String {
    format!("\"{}\" {AT_LOGON}", exe.display())
}
/// The entry that versions up to 0.1.1 wrote for this very program, in the new form.
fn renewed(line: &str, exe: &Path) -> Option<String> {
    line.trim().trim_matches('"').eq_ignore_ascii_case(&exe.display().to_string()).then(|| run_line(exe))
}
pub fn renew_autostart() {
    // Task Manager's switch stays as it is.
    if let Some(line) = util::reg_text(HKEY_CURRENT_USER, RUN, APP).and_then(|l| renewed(&l, &exe())) {
        let _ = util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &line);
    }
}
#[test]
fn only_our_own_old_entry_is_renewed() {
    let exe = Path::new(r"E:\a b\smooth.exe");
    let new = "\"E:\\a b\\smooth.exe\" --autostart";
    assert_eq!(renewed("\"E:\\a b\\smooth.exe\"", exe).as_deref(), Some(new));
    assert_eq!(renewed(new, exe), None);
    assert_eq!(renewed("\"E:\\other\\smooth.exe\"", exe), None);
}
pub fn set_autostart(on: bool) -> Done {
    util::reg_delete(HKEY_CURRENT_USER, APPROVED, APP);
    if on {
        util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &run_line(&exe()))
    } else {
        util::reg_delete(HKEY_CURRENT_USER, RUN, APP);
        Ok(())
    }
}

fn folder(var: &str, rest: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default()).join(rest)
}
fn home() -> PathBuf {
    folder("LOCALAPPDATA", r"Programs\Smooth")
}
fn shortcut() -> PathBuf {
    folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs\Smooth Plus.lnk")
}

/// Ask the running copy to leave, and wait until its file is free.
fn stop(file: &Path) -> Done {
    call(Call::Quit);
    for _ in 0..60 {
        if !file.exists() || std::fs::OpenOptions::new().write(true).open(file).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(wrong(tr("Smooth is still running")))
}

/// Whether this file is the setup: the same program under another name.
pub fn is_setup() -> bool {
    exe().file_stem().and_then(|n| n.to_str()).is_some_and(|n| n.to_ascii_lowercase().starts_with("smoothplus-setup"))
}

fn registered(to: &Path, name: Option<&str>, location: Option<&str>, command: Option<&str>) -> bool {
    name == Some("Smooth Plus")
        && location.is_some_and(|s| to.parent() == Some(Path::new(s)))
        && command == Some(format!("\"{}\" --uninstall", to.display()).as_str())
}

fn stop_installed(to: &Path) -> Done {
    if crate::win::there() {
        let pid = crate::win::call_if(Call::Quit, |pid| {
            util::process_path(pid).is_some_and(|p| Path::new(&p) == to)
        }).ok_or_else(|| wrong(tr("Close the other copy of Smooth before updating.")))?;
        if !crate::guard::ended(pid, Duration::from_secs(10)) {
            return Err(wrong(tr("Smooth is still running")));
        }
    }
    // The taskbar watcher also runs from this executable.
    for _ in 0..60 {
        if std::fs::OpenOptions::new().write(true).open(to).is_ok() { return Ok(()); }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(wrong(tr("Smooth is still running")))
}

fn clean_leftover_backups(to: &Path) {
    let Some(dir) = to.parent() else { return };
    let Some(stem) = to.file_stem().and_then(|s| s.to_str()) else { return };
    let prefix = format!("{stem}.");
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let Some(mid) = name.strip_prefix(&prefix).and_then(|n| n.strip_suffix(".bak")) else { continue };
        if !mid.is_empty() && mid.bytes().all(|b| b.is_ascii_digit()) {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn update_files(from: &Path, to: &Path, stop_bar: impl FnOnce(&Path) -> Done, mut start: impl FnMut(&Path) -> Done) -> Done {
    use std::fs;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(wrong)?.as_nanos();
    let stage = to.with_extension(format!("{stamp}.pending"));
    let prev = to.with_extension(format!("{stamp}.prev"));
    let backup = to.with_extension("bak");
    let mut input = fs::File::open(from).map_err(wrong)?;
    let mut output = fs::File::create_new(&stage).map_err(wrong)?;
    std::io::copy(&mut input, &mut output).map_err(wrong)?;
    output.sync_all().map_err(wrong)?;
    drop(output);
    // Keep the current file in a temporary link first so a failed attempt does not overwrite an earlier smooth.bak.
    if let Err(e) = fs::hard_link(to, &prev) {
        let _ = fs::remove_file(&stage);
        return Err(wrong(e));
    }
    if let Err(e) = stop_bar(to) {
        let _ = fs::remove_file(&stage);
        let _ = fs::remove_file(&prev);
        return Err(e);
    }
    if let Err(e) = fs::rename(&stage, to) {
        let _ = fs::remove_file(&stage);
        let _ = fs::remove_file(&prev);
        let _ = start(to);
        return Err(wrong(e));
    }
    if let Err(e) = start(to) {
        if let Err(restore) = fs::rename(&prev, to) {
            return Err(wrong(format!("{} {}\n{restore}", tr("Could not restore the previous file. Backup"), prev.display())));
        }
        let _ = start(to);
        return Err(wrong(format!("{}\n{e}", tr("The new version could not start. The previous file was restored."))));
    }
    // Keep exactly one rollback copy (smooth.bak), replacing the previous backup after the new version starts.
    if fs::rename(&prev, &backup).is_err() {
        let _ = fs::remove_file(&backup);
        let _ = fs::rename(&prev, &backup);
    }
    clean_leftover_backups(to);
    Ok(())
}

/// What is new, as the setup shows it: the part of `CHANGELOG.md` for this version.
fn setup_changelog(russian: bool) -> String {
    use smooth_core::release::{changes, Note, Version};
    let line = |(i, n): (usize, &Note)| match n {
        Note::Head(t) => format!("{}{t}:", if i > 0 { "\n" } else { "" }),
        Note::Item(t) => format!("• {t}"),
        Note::Text(t) => t.clone(),
    };
    // A message box cannot scroll: on a small screen its buttons would end up below the edge.
    let (mut part, mut items, mut cut) = (0, 0, false);
    let mut all = changes(include_str!("../../../CHANGELOG.md"), Version::own(), russian);
    all.retain(|n| {
        match n {
            Note::Head(_) => (part, items) = (part + 1, 0),
            _ => items += 1,
        }
        let fits = items <= if part < 2 { 8 } else { 3 };
        cut |= !fits;
        fits
    });
    let text = all.iter().enumerate().map(line).collect::<Vec<_>>().join("\n");
    match (cut, russian) {
        (false, _) => text,
        (_, true) => text + "\n\nЭто не всё: полный список на странице выпуска.",
        (_, false) => text + "\n\nThere is more: the page of the release has the whole list.",
    }
}

fn update_prompt(dir: &Path, russian: bool) -> String {
    let head = if russian {
        "Обновить Smooth Plus в этой папке? Панель закроется и запустится снова. Настройки и резервная копия прежней версии сохранятся."
    } else {
        "Update Smooth Plus here? The bar will close and restart. Your settings and a backup of the previous version will be kept."
    };
    format!("{head}\n\n{}\n\n{}", dir.display(), setup_changelog(russian))
}

fn install_prompt(russian: bool) -> String {
    let head = if russian {
        "Установить Smooth Plus?\n\nВ меню «Пуск» появится ярлык Smooth Plus. Панель запустится после установки.\n\nО новых версиях панель скажет сама, ставятся они только по кнопке."
    } else {
        "Install Smooth Plus?\n\nA Smooth Plus shortcut will appear in the Start menu. The bar will launch after installation.\n\nThe bar tells you about new versions; they are installed only when you say so."
    };
    format!("{head}\n\n{}", setup_changelog(russian))
}

pub fn setup() -> Done {
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;
    // The setup process exits immediately after this call returns.
    unsafe {
        let _mutex = CreateMutexW(None, false, w!("Local\\SmoothPlusSetup"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Err(wrong(tr("Another setup is running.")));
        }
    }
    let ru = smooth_core::i18n::russian();
    let to = home().join("smooth.exe");
    let field = |key| util::reg_text(HKEY_CURRENT_USER, REMOVE, key);
    let name = field("DisplayName");
    if to.try_exists().map_err(wrong)? || name.is_some() {
        if !to.is_absolute() || !to.is_file() || to.is_symlink() || std::env::var_os("SMOOTH_HOME").is_some()
            || !registered(&to, name.as_deref(), field("InstallLocation").as_deref(), field("UninstallString").as_deref()) {
            return Err(wrong(tr("The installed copy could not be verified. No changes were made.")));
        }
        let prompt = update_prompt(&home(), ru);
        if unsafe { MessageBoxW(None, &HSTRING::from(prompt), w!("Smooth Plus"), MB_YESNO | MB_ICONQUESTION) } != IDYES {
            return Ok(());
        }
        return update_files(&exe(), &to, stop_installed, |path| Command::new(path).spawn().map(|_| ()).map_err(wrong));
    }
    if folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs\Smooth.lnk").exists() || home().join("smooth.exe").exists() || shortcut().exists() || util::data_dir().join("config.toml").exists() {
        return Err(wrong(tr("There is already a Smooth or its settings here. Nothing was installed, so that nothing is lost.")));
    }
    let prompt = install_prompt(ru);
    if unsafe { MessageBoxW(None, &HSTRING::from(prompt), w!("Smooth Plus"), MB_YESNO | MB_ICONQUESTION) } != IDYES {
        return Ok(());
    }
    install()
}

/// Copy this program to the user's programs, with a shortcut and an entry in Installed apps.
pub fn install() -> Done {
    // Shortcuts are written by a COM object.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let (from, to) = (exe(), home().join("smooth.exe"));
    if from != to {
        if !is_setup() { stop(&to)?; }
        std::fs::create_dir_all(home()).map_err(wrong)?;
        if is_setup() {
            let mut input = std::fs::File::open(&from).map_err(wrong)?;
            let mut output = std::fs::File::create_new(&to).map_err(wrong)?;
            std::io::copy(&mut input, &mut output).map_err(wrong)?;
            output.sync_all().map_err(wrong)?;
        } else {
            std::fs::copy(&from, &to).map_err(wrong)?;
        }
    }
    let path = to.to_string_lossy();
    apps::write_link(&shortcut(), &path, "", tr("A shell for Windows 11"))?;
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    for (k, v) in [
        ("DisplayName", "Smooth Plus"),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("Publisher", env!("CARGO_PKG_AUTHORS")),
        ("DisplayIcon", &path),
        ("InstallLocation", &home().to_string_lossy()),
        ("UninstallString", &format!("\"{path}\" --uninstall")),
    ] {
        util::reg_set_text(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    for (k, v) in [("EstimatedSize", size), ("NoModify", 1), ("NoRepair", 1)] {
        util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    if from != to {
        // From now on Windows starts the installed copy, not the downloaded one.
        if util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some() {
            util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{path}\""))?;
        }
        Command::new(&to).spawn().map_err(wrong)?;
    }
    Ok(())
}

#[cfg(test)]
mod setup_tests {
    use super::*;
    #[test]
    fn only_a_matching_plus_installation_can_update() {
        let to = Path::new(r"C:\User\Programs\Smooth\smooth.exe");
        let dir = Some(r"C:\User\Programs\Smooth");
        let cmd = Some(r#""C:\User\Programs\Smooth\smooth.exe" --uninstall"#);
        assert!(registered(to, Some("Smooth Plus"), dir, cmd));
        assert!(!registered(to, Some("Smooth"), dir, cmd));
        assert!(!registered(to, Some("Smooth Plus"), Some(r"C:\Other"), cmd));
        assert!(!registered(to, Some("Smooth Plus"), dir, None));
    }

    #[test]
    fn setup_prompts_separate_main_and_minor_changes() {
        let dir = Path::new(r"C:\User\Programs\Smooth");
        for (ru, main_hdr, minor_hdr) in [
            (true, "Главное, что поменялось:", "Мелкие изменения и исправления:"),
            (false, "Main changes:", "Minor changes and fixes:"),
        ] {
            let up = update_prompt(dir, ru);
            let ins = install_prompt(ru);
            for text in [&up, &ins] {
                let main_pos = text.find(main_hdr).expect("missing main changes heading");
                let minor_pos = text.find(minor_hdr).expect("missing minor changes heading");
                assert!(main_pos < minor_pos, "main changes must appear before minor changes");
                assert!(text.matches('•').count() <= 11, "the buttons must stay on a small screen");
            }
            assert!(up.contains(&dir.display().to_string()));
        }
    }

    #[test]
    fn update_keeps_profile_and_recovers_on_failure() {
        use std::fs;
        for scenario in ["ok", "busy", "launch"] {
            let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let dir = std::env::temp_dir().join(format!("smooth-update-{id}-{scenario}"));
            fs::create_dir(&dir).unwrap();
            let (src, dst, bak, cfg) = (dir.join("setup.bin"), dir.join("smooth.bin"), dir.join("smooth.bak"), dir.join("config.toml"));
            let legacy_bak = dir.join("smooth.123456.bak");
            fs::write(&src, b"new").unwrap();
            fs::write(&dst, b"old").unwrap();
            fs::write(&bak, b"older").unwrap();
            fs::write(&legacy_bak, b"legacy").unwrap();
            fs::write(&cfg, b"custom").unwrap();
            let mut starts = Vec::new();
            let result = update_files(&src, &dst, |p| {
                assert_eq!(fs::read(p).unwrap(), b"old");
                if scenario == "busy" { Err(wrong("busy")) } else { Ok(()) }
            }, |p| {
                starts.push(fs::read_to_string(p).unwrap());
                if scenario == "launch" && starts.len() == 1 { Err(wrong("launch")) } else { Ok(()) }
            });
            assert_eq!(result.is_ok(), scenario == "ok");
            assert_eq!(fs::read(&cfg).unwrap(), b"custom");
            assert_eq!(fs::read(&dst).unwrap(), if scenario == "ok" { b"new" } else { b"old" });
            let leftover = |ext: &str| fs::read_dir(&dir).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == ext)).count();
            assert_eq!(leftover("pending"), 0);
            assert_eq!(leftover("prev"), 0);
            match scenario {
                "ok" => {
                    assert_eq!(starts, ["new"]);
                    assert_eq!(fs::read(&bak).unwrap(), b"old");
                    assert!(!legacy_bak.exists());
                    assert_eq!(leftover("bak"), 1);
                    // A second update overwrites smooth.bak with the newly replaced version.
                    fs::write(&src, b"newer").unwrap();
                    update_files(&src, &dst, |_| Ok(()), |p| {
                        starts.push(fs::read_to_string(p).unwrap());
                        Ok(())
                    }).unwrap();
                    assert_eq!(starts, ["new", "newer"]);
                    assert_eq!(fs::read(&dst).unwrap(), b"newer");
                    assert_eq!(fs::read(&bak).unwrap(), b"new");
                    assert_eq!(leftover("bak"), 1);
                    assert_eq!(leftover("pending"), 0);
                    assert_eq!(leftover("prev"), 0);
                }
                "busy" => {
                    assert!(starts.is_empty());
                    assert_eq!(fs::read(&bak).unwrap(), b"older");
                }
                _ => {
                    assert_eq!(starts, ["new", "old"]);
                    assert_eq!(fs::read(&bak).unwrap(), b"older");
                }
            }
        }
    }
}

/// After an update: *Installed apps* in Windows should show the version that is there now.
pub fn refresh() {
    let to = home().join("smooth.exe");
    if exe() != to || util::reg_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion").is_none() {
        return;
    }
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    let _ = util::reg_set_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion", env!("CARGO_PKG_VERSION"));
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, "EstimatedSize", size);
}

/// Undo all of it. Settings and lists are deleted only when the user says so.
pub fn uninstall() -> Done {
    let ask = |text: &str, kind| unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(APP), kind | MB_SETFOREGROUND) };
    if ask(tr("Remove Smooth from this computer?"), MB_YESNO | MB_ICONQUESTION) != IDYES {
        return Ok(());
    }
    let to = home().join("smooth.exe");
    call(Call::Quit);
    std::thread::sleep(Duration::from_millis(1500));
    taskbar::restore();
    crate::helper::uninstall(0);
    let _ = claude_undo();
    set_autostart(false)?;
    let _ = std::fs::remove_file(shortcut());
    if exe() == to {
        crate::update::clean();
    }
    util::reg_delete_tree(HKEY_CURRENT_USER, REMOVE);
    // A folder chosen by a variable may hold more than our files.
    let ours = std::env::var_os("SMOOTH_HOME").is_none() && util::data_dir().exists();
    if ours && ask(tr("Delete your settings, notes and lists too?"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES {
        let _ = std::fs::remove_dir_all(util::data_dir());
    }
    ask(tr("Smooth has been removed."), MB_OK | MB_ICONINFORMATION);
    if exe() == to {
        // A running program cannot delete itself, so a command does it a moment later:
        // this one file, and its folder if nothing else is in it.
        let line = format!("/C ping -n 4 127.0.0.1 >nul & del /q \"{}\" & rmdir \"{}\"", to.display(), home().display());
        Command::new("cmd.exe").raw_arg(line).current_dir(std::env::temp_dir()).creation_flags(CREATE_NO_WINDOW.0).spawn().map_err(wrong)?;
    } else {
        let _ = std::fs::remove_file(&to);
        let _ = std::fs::remove_dir(home());
    }
    Ok(())
}

pub fn failed(e: &Error) {
    if std::env::var_os("SMOOTH_TEST").is_some() {
        return eprintln!("{e}");
    }
    unsafe {
        MessageBoxW(None, &HSTRING::from(e.message()), w!("Smooth"), MB_OK | MB_ICONERROR);
    }
}

// Claude Code tells its status line command how much of the limits is used. Being that command
// is the documented way to know, and needs no access to the user's account.

const FLAG: &str = "--claude-statusline";

fn claude_settings() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| folder("USERPROFILE", ".claude")).join("settings.json")
}
/// The status line the user had before, which keeps working.
fn earlier_line() -> PathBuf {
    util::data_dir().join("claude-line.txt")
}
fn read_settings() -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let p = claude_settings();
    match std::fs::read_to_string(&p) {
        Ok(t) if t.trim().is_empty() => Ok(Default::default()),
        Ok(t) => match serde_json::from_str(t.trim_start_matches('\u{feff}')) {
            Ok(serde_json::Value::Object(m)) => Ok(m),
            // Better not to touch a file we do not understand.
            _ => Err(format!("{}: {}", tr("This file cannot be read"), p.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e.to_string()),
    }
}
fn write_settings(m: serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(m)).map_err(|e| e.to_string())?;
    write_atomic(&claude_settings(), (text + "\n").as_bytes()).map_err(|e| e.to_string())
}
fn line_of(m: &serde_json::Map<String, serde_json::Value>) -> Option<&str> {
    m.get("statusLine")?.get("command")?.as_str()
}
pub fn claude_ready() -> bool {
    read_settings().is_ok_and(|m| line_of(&m).is_some_and(|c| c.contains(FLAG)))
}
/// Called only when the user asks for it.
pub fn claude_setup() -> Result<(), String> {
    let mut m = read_settings()?;
    let p = claude_settings();
    if !p.parent().is_some_and(|d| d.is_dir()) {
        return Err(tr("Claude Code was not found on this computer").into());
    }
    match line_of(&m) {
        Some(c) if c.contains(FLAG) => {}
        Some(c) => write_atomic(&earlier_line(), c.as_bytes()).map_err(|e| e.to_string())?,
        None => {
            let _ = std::fs::remove_file(earlier_line());
        }
    }
    let copy = p.with_extension("json.before-smooth");
    if p.exists() && !copy.exists() {
        std::fs::copy(&p, &copy).map_err(|e| e.to_string())?;
    }
    // Runs in whatever shell Claude Code uses: forward slashes work in all of them.
    let path = util::short_path(&exe()).replace('\\', "/");
    let path = if path.contains(' ') { format!("\"{path}\"") } else { path };
    let mut line = m.get("statusLine").and_then(|l| l.as_object()).cloned().unwrap_or_default();
    line.insert("type".into(), "command".into());
    line.insert("command".into(), format!("{path} {FLAG}").into());
    m.insert("statusLine".into(), line.into());
    write_settings(m)
}
fn claude_undo() -> Result<(), String> {
    let mut m = read_settings()?;
    if !line_of(&m).is_some_and(|c| c.contains(FLAG)) {
        return Ok(());
    }
    match std::fs::read_to_string(earlier_line()) {
        Ok(c) => m["statusLine"]["command"] = c.into(),
        Err(_) => {
            m.shift_remove("statusLine");
        }
    }
    write_settings(m)
}

/// Windows would look in its own folder first and find the `bash` of its Linux subsystem there.
fn git_bash() -> Option<PathBuf> {
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase();
    let path = std::env::var_os("PATH")?;
    let told = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").map(PathBuf::from);
    let found = std::env::split_paths(&path).filter(|d| {
        let d = d.to_string_lossy().to_lowercase();
        !d.starts_with(&windows) && !d.contains("windowsapps")
    });
    told.into_iter().chain(found.map(|d| d.join("bash.exe"))).find(|p| p.is_file())
}

/// The status line itself: remember the limits, then print what the user's own line prints.
pub fn claude_line() {
    let mut json = String::new();
    let _ = std::io::stdin().read_to_string(&mut json);
    let plan = smooth_core::usage::claude(&json, util::now());
    if plan.is_some() {
        let _ = write_atomic(&crate::jobs::claude_file(), json.as_bytes());
    }
    if let Ok(line) = std::fs::read_to_string(earlier_line()) {
        let bash = (std::env::var_os("MSYSTEM").is_some() || std::env::var_os("SHELL").is_some()).then(git_bash).flatten();
        let args = if bash.is_some() { &["-c"][..] } else { &["-NoProfile", "-Command"][..] };
        let mut c = Command::new(bash.unwrap_or("powershell.exe".into()));
        c.args(args).arg(line).stdin(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
        if let Ok(mut p) = c.spawn() {
            if let Some(mut i) = p.stdin.take() {
                let _ = i.write_all(json.as_bytes());
            }
            let _ = p.wait();
            return;
        }
    }
    let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    let ai = smooth_core::config::Config::load(&crate::app::file("config.toml")).ai;
    let left = if ai.count == smooth_core::config::Count::Left { " left" } else { "" };
    let mut out = v.pointer("/model/display_name").and_then(|m| m.as_str()).unwrap_or("Claude").to_string();
    for w in plan.iter().flat_map(|p| &p.windows) {
        out += &format!(" · {} {:.0}%{left}", if w.length < 86400 { "5h" } else { "7d" }, ai.shown(w.used / 100.0) * 100.0);
    }
    println!("{out}");
}
