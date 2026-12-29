//! The panel owns installation and policy. The elevated worker only serves one local connection.
use crate::util;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow, SW_HIDE};

mod pipe;
mod wire;
mod worker;
pub(crate) use pipe::lease;
pub(crate) use wire::State;
pub use worker::{connect, disconnect, serve};
pub(crate) use worker::{forward, front, route, sync, switch_end};

// Bump only for a change to the worker or the wire format.
pub const VERSION: u32 = 2;
const PREFIX: &str = "SmoothPlusHelper-";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rights { Plain, Raised, Whole }

struct Owned(HANDLE);
// Kernel objects can be waited on across threads. Only the owner closes the handle.
unsafe impl Send for Owned {}
unsafe impl Sync for Owned {}
impl Drop for Owned {
    fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } }
}

fn token(process: HANDLE) -> Result<Owned> {
    let mut t = HANDLE::default();
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut t)?; }
    Ok(Owned(t))
}

fn token_sid(process: HANDLE) -> Result<String> {
    let t = token(process)?;
    let mut buf = [0usize; 128];
    let mut n = 0;
    unsafe {
        GetTokenInformation(t.0, TokenUser, Some(buf.as_mut_ptr().cast()), size_of_val(&buf) as u32, &mut n)?;
        sid_text((*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid)
    }
}

fn sid_text(id: PSID) -> Result<String> {
    unsafe {
        let mut s = PWSTR::null();
        ConvertSidToStringSidW(id, &mut s)?;
        let value = s.to_string();
        let _ = LocalFree(Some(HLOCAL(s.0.cast())));
        Ok(value?)
    }
}

// The scheduler can return a resolved account name instead of the registered SID.
fn principal_sid(user: String) -> Result<String> {
    if user.starts_with("S-1-") { return Ok(user); }
    let mut buf = [0u32; 32];
    let mut domain = [0u16; 256];
    let mut size = size_of_val(&buf) as u32;
    let mut len = domain.len() as u32;
    let mut kind = SID_NAME_USE::default();
    let id = PSID(buf.as_mut_ptr().cast());
    unsafe { LookupAccountNameW(None, &HSTRING::from(user), Some(id), &mut size, Some(PWSTR(domain.as_mut_ptr())), &mut len, &mut kind)?; }
    sid_text(id)
}

pub fn sid() -> Result<String> { token_sid(unsafe { GetCurrentProcess() }) }

fn session(pid: u32) -> Result<u32> {
    let mut id = 0;
    unsafe { ProcessIdToSessionId(pid, &mut id)?; }
    Ok(id)
}

fn classify() -> Result<Rights> {
    unsafe {
        let t = token(GetCurrentProcess())?;
        let mut n = 0;
        let mut kind = TOKEN_ELEVATION_TYPE::default();
        GetTokenInformation(t.0, TokenElevationType, Some(&raw mut kind as _), size_of_val(&kind) as _, &mut n)?;
        if kind == TokenElevationTypeFull { return Ok(Rights::Raised); }
        if kind == TokenElevationTypeLimited {
            let mut linked = TOKEN_LINKED_TOKEN::default();
            GetTokenInformation(t.0, TokenLinkedToken, Some(&raw mut linked as _), size_of_val(&linked) as _, &mut n)?;
            let other = Owned(linked.LinkedToken);
            let mut group = [0u32; 32];
            let mut len = size_of_val(&group) as u32;
            let admin = PSID(group.as_mut_ptr().cast());
            CreateWellKnownSid(WinBuiltinAdministratorsSid, None, Some(admin), &mut len)?;
            let mut yes = BOOL::default();
            CheckTokenMembership(Some(other.0), admin, &mut yes)?;
            if yes.as_bool() { return Ok(Rights::Plain); }
        }
        Ok(Rights::Whole)
    }
}

pub fn rights() -> Rights {
    static KIND: OnceLock<Rights> = OnceLock::new();
    *KIND.get_or_init(|| classify().unwrap_or(Rights::Whole))
}

pub fn elevated() -> bool {
    unsafe {
        let Ok(t) = token(GetCurrentProcess()) else { return false };
        let mut e = TOKEN_ELEVATION::default();
        let mut n = 0;
        GetTokenInformation(t.0, TokenElevation, Some(&raw mut e as _), size_of_val(&e) as _, &mut n).is_ok() && e.TokenIsElevated != 0
    }
}

fn file() -> Result<PathBuf> {
    let base = util::take(unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None)? });
    if !Path::new(&base).is_absolute() { return Err(E_FAIL.into()); }
    Ok(PathBuf::from(base).join("Smooth Plus").join("Smooth Plus Helper.exe"))
}

fn ordinary(p: &Path, dir: bool) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() == dir && m.file_attributes() & 0x400 == 0)
}

fn same(a: &str, b: &str) -> bool {
    use windows::Win32::Globalization::{CompareStringOrdinal, CSTR_EQUAL};
    unsafe { CompareStringOrdinal(&a.encode_utf16().collect::<Vec<_>>(), &b.encode_utf16().collect::<Vec<_>>(), true) == CSTR_EQUAL }
}

fn args(panel: &str) -> String { format!("--helper {VERSION} \"{panel}\"") }

fn xml(user: &str, exe: &Path, panel: &str) -> String {
    fn escape(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
    }
    let path = escape(&exe.to_string_lossy());
    let cwd = escape(&exe.parent().unwrap().to_string_lossy());
    let arguments = escape(&args(panel));
    let user = escape(user);
    format!(r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<Principals><Principal id="User"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>
<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
<IdleSettings><StopOnIdleEnd>false</StopOnIdleEnd></IdleSettings>
<AllowStartOnDemand>true</AllowStartOnDemand><Enabled>true</Enabled>
<ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority></Settings>
<Actions Context="User"><Exec><Command>{path}</Command><Arguments>{arguments}</Arguments><WorkingDirectory>{cwd}</WorkingDirectory></Exec></Actions></Task>"#)
}

struct Apartment(bool);
impl Drop for Apartment {
    fn drop(&mut self) { if self.0 { unsafe { CoUninitialize() } } }
}

fn scheduler<T>(f: impl FnOnce(&ITaskFolder, &str, &BSTR) -> Result<T>) -> Result<T> {
    unsafe {
        let _apt = Apartment(CoInitializeEx(None, COINIT_MULTITHREADED).is_ok());
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let empty = VARIANT::default();
        service.Connect(&empty, &empty, &empty, &empty)?;
        let root = service.GetFolder(&BSTR::from("\\"))?;
        let user = sid()?;
        f(&root, &user, &BSTR::from(format!("{PREFIX}{user}")))
    }
}

struct Task {
    enabled: bool,
    highest: bool,
    user: String,
    path: String,
    arguments: String,
}

impl Task {
    fn read(task: &IRegisteredTask) -> Result<Self> {
        unsafe {
            let def = task.Definition()?;
            let principal = def.Principal()?;
            let (mut user, mut path, mut arguments) = (BSTR::new(), BSTR::new(), BSTR::new());
            let mut level = TASK_RUNLEVEL_TYPE::default();
            let mut logon = TASK_LOGON_TYPE::default();
            principal.UserId(&mut user)?;
            principal.RunLevel(&mut level)?;
            principal.LogonType(&mut logon)?;
            let actions = def.Actions()?;
            let mut count = 0;
            actions.Count(&mut count)?;
            if count != 1 || logon != TASK_LOGON_INTERACTIVE_TOKEN { return Err(E_FAIL.into()); }
            let exec: IExecAction = actions.get_Item(1)?.cast()?;
            exec.Path(&mut path)?;
            exec.Arguments(&mut arguments)?;
            Ok(Self { enabled: task.Enabled()?.as_bool(), highest: level == TASK_RUNLEVEL_HIGHEST,
                user: principal_sid(user.to_string())?, path: path.to_string(), arguments: arguments.to_string() })
        }
    }

    fn matches(&self, user: &str, exe: &str, panel: &str) -> bool {
        self.enabled && self.highest && self.user == user && same(&self.path, exe)
            && self.arguments.starts_with("--helper ") && same(&self.arguments, &args(panel))
    }
}

pub fn exists() -> bool {
    scheduler(|root, _, name| unsafe { root.GetTask(name).map(|_| ()) }).is_ok()
}

fn checked(root: &ITaskFolder, name: &BSTR, user: &str, panel: &str) -> Result<IRegisteredTask> {
    let exe = file()?;
    let task = unsafe { root.GetTask(name)? };
    if ordinary(exe.parent().unwrap(), true) && ordinary(&exe, false)
        && Task::read(&task)?.matches(user, &exe.to_string_lossy(), panel) {
        Ok(task)
    } else { Err(E_FAIL.into()) }
}

pub fn ready(panel: &str) -> bool {
    scheduler(|root, user, name| checked(root, name, user, panel).map(|_| ())).is_ok()
}

pub fn run(plain: bool) -> Result<()> {
    let panel = std::env::current_exe()?;
    scheduler(|root, user, name| unsafe {
        let task = checked(root, name, user, &panel.to_string_lossy())?;
        // The session is named first: the same user may be signed in twice. Not every edition lets an ordinary
        // program name it, and the plain way does the same for the only one signed in.
        if plain || task.RunEx(&VARIANT::default(), TASK_RUN_USE_SESSION_ID.0, session(std::process::id())? as i32, &BSTR::new()).is_err() {
            task.Run(&VARIANT::default())?;
        }
        Ok(())
    })
}

fn retry(start: Instant, mut f: impl FnMut() -> std::io::Result<()>) -> Result<()> {
    loop {
        match f() {
            Ok(()) => return Ok(()),
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) && start.elapsed() < Duration::from_secs(5) =>
                std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e.into()),
        }
    }
}

pub fn setup(user: &str, panel: &str) -> Result<()> {
    let current = std::env::current_exe()?;
    if !elevated() || user != sid()? || !Path::new(panel).is_absolute() || !same(&current.to_string_lossy(), panel) || panel.contains('"') {
        return Err(E_ACCESSDENIED.into());
    }
    let exe = file()?;
    let dir = exe.parent().unwrap();
    if let Err(e) = fs::create_dir(dir) {
        if e.kind() != std::io::ErrorKind::AlreadyExists { return Err(e.into()); }
    }
    if !ordinary(dir, true) { return Err(E_ACCESSDENIED.into()); }
    let tmp = dir.join(format!("helper-{}.tmp", std::process::id()));
    let mut out = fs::File::create_new(&tmp)?;
    let copied = fs::File::open(current).and_then(|mut source| std::io::copy(&mut source, &mut out));
    drop(out);
    if let Err(e) = copied.map_err(Error::from).and_then(|_| retry(Instant::now(), || fs::rename(&tmp, &exe))) {
        let _ = fs::remove_file(tmp);
        return Err(e);
    }
    scheduler(|root, _, name| unsafe {
        let acl = format!("D:P(A;;FA;;;BA)(A;;FA;;;SY)(A;;GRGX;;;{user})");
        root.RegisterTask(name, &BSTR::from(xml(user, &exe, panel)), TASK_CREATE_OR_UPDATE.0 | TASK_DONT_ADD_PRINCIPAL_ACE.0,
            &VARIANT::from(user), &VARIANT::default(), TASK_LOGON_INTERACTIVE_TOKEN, &VARIANT::from(acl.as_str()))?;
        Ok(())
    })
}

pub fn remove(user: &str) -> Result<()> {
    if !elevated() || user != sid()? { return Err(E_ACCESSDENIED.into()); }
    scheduler(|root, _, name| unsafe {
        let task = root.GetTask(name)?;
        let exe = file()?;
        let mut running = Vec::new();
        // A worker can finish while the scheduler is enumerating it.
        if let Ok(instances) = task.GetInstances(0) {
            for i in 1..=instances.Count().unwrap_or(0) {
                let Ok(pid) = instances.get_Item(&VARIANT::from(i)).and_then(|item| item.EnginePID()) else { continue };
                if util::process_path(pid).is_some_and(|p| same(&p, &exe.to_string_lossy())) {
                    if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) { running.push(Owned(p)); }
                }
            }
        }
        root.DeleteTask(name, 0)?;
        let start = Instant::now();
        for p in running {
            let left = Duration::from_secs(5).saturating_sub(start.elapsed());
            WaitForSingleObject(p.0, left.as_millis() as _);
        }
        let tasks = root.GetTasks(TASK_ENUM_HIDDEN.0)?;
        for i in 1..=tasks.Count()? {
            if tasks.get_Item(&VARIANT::from(i))?.Name()?.to_string().to_ascii_lowercase().starts_with(&PREFIX.to_ascii_lowercase()) { return Ok(()); }
        }
        let dir = exe.parent().unwrap();
        if ordinary(dir, true) {
            if ordinary(&exe, false) { retry(start, || fs::remove_file(&exe))?; }
            if fs::read_dir(dir)?.next().is_none() { fs::remove_dir(dir)?; }
        }
        Ok(())
    })
}

pub enum Asked { Done, Refused, Failed(String) }

/// Whether Windows gives administrator rights without a question, as its lowest setting does.
fn silent() -> bool {
    const POLICY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";
    util::reg_u32(windows::Win32::System::Registry::HKEY_LOCAL_MACHINE, POLICY, "ConsentPromptBehaviorAdmin") == Some(0)
}

/// Run this program once with administrator rights and wait for it. `owner`: a window of ours, or 0.
pub fn ask_raised(args: &str, owner: isize) -> Asked {
    // Windows only shows its question above everything if the window that asks is in front. Otherwise it waits as a
    // blinking button on the taskbar, which is hidden here.
    let before = unsafe { GetForegroundWindow() };
    let owner = if owner == 0 || silent() {
        HWND::default()
    } else if crate::wins::pid(before) == std::process::id() {
        before
    } else {
        util::hwnd(owner)
    };
    if !owner.is_invalid() {
        crate::wins::focus(util::id(owner), false);
    }
    let result = raise(args, owner);
    unsafe {
        if !owner.is_invalid() && before != owner && GetForegroundWindow() == owner {
            let _ = SetForegroundWindow(before);
        }
    }
    result
}

fn raise(args: &str, owner: HWND) -> Asked {
    fn wait(args: &str, owner: HWND) -> Result<()> {
        let exe = HSTRING::from(std::env::current_exe()?.as_os_str());
        let params = HSTRING::from(args);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as _, fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: w!("runas"), lpFile: PCWSTR(exe.as_ptr()), lpParameters: PCWSTR(params.as_ptr()),
            hwnd: owner, nShow: SW_HIDE.0, ..Default::default()
        };
        unsafe {
            ShellExecuteExW(&raw mut info)?;
            let process = Owned(info.hProcess);
            if WaitForSingleObject(process.0, INFINITE) != WAIT_OBJECT_0 { return Err(Error::from_thread()); }
            let mut exit = 1;
            GetExitCodeProcess(process.0, &mut exit)?;
            if exit != 0 { return Err(Error::new(E_FAIL, format!("Smooth Plus Helper (exit {exit})"))); }
        }
        Ok(())
    }
    match wait(args, owner) {
        Ok(()) => Asked::Done,
        Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Asked::Refused,
        Err(e) => Asked::Failed(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registration_and_identity() {
        let exe = r"C:\Program Files\Smooth Plus\Smooth Plus Helper.exe";
        let panel = r"D:\A & B\Панель.exe";
        let x = xml("S-1-5-21", Path::new(exe), panel);
        assert!(x.contains(&format!("--helper {VERSION} &quot;D:\\A &amp; B\\Панель.exe&quot;")));
        assert!(!x.contains("<Triggers"));
        for setting in ["InteractiveToken", "HighestAvailable", "Parallel", "<ExecutionTimeLimit>PT0S", "<Priority>4",
            "<DisallowStartIfOnBatteries>false", "<StopIfGoingOnBatteries>false", "<StopOnIdleEnd>false", "<AllowStartOnDemand>true"] {
            assert!(x.contains(setting), "{setting}");
        }
        let mut t = Task { enabled: true, highest: true, user: "a".into(), path: exe.into(), arguments: args(panel) };
        let matches = |t: &Task| t.matches("a", exe, &panel.to_lowercase());
        assert!(matches(&t));
        assert!(!t.matches("b", exe, panel));
        assert!(!t.matches("a", "other", panel));
        assert!(!t.matches("a", exe, "other"));
        t.enabled = false;
        assert!(!matches(&t));
        t.enabled = true;
        t.highest = false;
        assert!(!matches(&t));
        t.highest = true;
        t.arguments = args(panel).replace(&format!("--helper {VERSION}"), "--helper 0");
        assert!(!matches(&t));
    }
}
