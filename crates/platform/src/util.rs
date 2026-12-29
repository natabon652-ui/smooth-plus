//! Small helpers shared by the other modules.
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Time::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn hwnd(h: isize) -> HWND {
    HWND(h as _)
}
pub fn id(h: HWND) -> isize {
    h.0 as isize
}
/// Text of a fixed-size, zero-terminated buffer.
pub fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())])
}
/// Take over a string allocated by COM.
pub fn take(p: PWSTR) -> String {
    unsafe {
        if p.is_null() {
            return String::new();
        }
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// `%LOCALAPPDATA%\Smooth`, or `SMOOTH_HOME` for tests and portable use.
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("SMOOTH_HOME") {
        return p.into();
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join(smooth_core::APP)
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
const EPOCH: i64 = 11_644_473_600;
/// Seconds of local time for a moment in UTC, daylight saving included.
pub fn to_local(utc: i64) -> i64 {
    unsafe {
        let t = ((utc + EPOCH) * 10_000_000) as u64;
        let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
        let (mut s, mut l, mut out) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
        if FileTimeToSystemTime(&ft, &mut s).is_err() || SystemTimeToTzSpecificLocalTime(None, &s, &mut l).is_err() || SystemTimeToFileTime(&l, &mut out).is_err() {
            return utc;
        }
        ((out.dwHighDateTime as u64) << 32 | out.dwLowDateTime as u64) as i64 / 10_000_000 - EPOCH
    }
}
/// How many seconds the clocks in a time zone such as `Asia/Tokyo` are ahead of UTC at that moment.
pub fn zone_ahead(zone: &str, utc: i64) -> Option<i64> {
    use windows::Globalization::{Calendar, CalendarIdentifiers, ClockIdentifiers};
    let c = Calendar::CreateCalendarWithTimeZone(
        &windows_collections::IIterable::<HSTRING>::from(vec![HSTRING::from("en-US")]),
        &CalendarIdentifiers::Gregorian().ok()?,
        &ClockIdentifiers::TwentyFourHour().ok()?,
        &HSTRING::from(zone),
    )
    .ok()?;
    c.SetDateTime(windows::Foundation::DateTime { UniversalTime: (utc + EPOCH) * 10_000_000 }).ok()?;
    let day = smooth_core::date::Date::new(c.Year().ok()?, c.Month().ok()? as u8, c.Day().ok()? as u8);
    // Seconds are the same everywhere.
    Some(day.at((c.Hour().ok()? * 60 + c.Minute().ok()?) as i64) - (utc - utc.rem_euclid(60)))
}
#[cfg(test)]
mod zones {
    #[test]
    fn clocks_elsewhere() {
        let utc = |m, d| smooth_core::date::Date::new(2026, m, d).at(12 * 60) + 17;
        assert_eq!(super::zone_ahead("Asia/Tokyo", utc(7, 1)), Some(9 * 3600));
        assert_eq!(super::zone_ahead("Asia/Kolkata", utc(12, 27)), Some(5 * 3600 + 1800));
        // Summer time, and the day before.
        assert_eq!(super::zone_ahead("Europe/Berlin", utc(7, 1)), Some(2 * 3600));
        assert_eq!(super::zone_ahead("Europe/Berlin", utc(12, 27)), Some(3600));
        assert_eq!(super::zone_ahead("Pacific/Honolulu", utc(1, 1) - 12 * 3600), Some(-10 * 3600));
        assert_eq!(super::zone_ahead("Not/There", utc(1, 1)), None);
    }
}
pub fn local_now() -> i64 {
    to_local(now())
}

pub fn reg_u32(root: HKEY, path: &str, name: &str) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(root, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)) }.is_ok().then_some(v)
}
pub fn reg_bytes(root: HKEY, path: &str, name: &str) -> Option<Vec<u8>> {
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    unsafe {
        let mut n = 0u32;
        RegGetValueW(root, &path, &name, RRF_RT_ANY, None, None, Some(&mut n)).ok().ok()?;
        let mut v = vec![0u8; n as usize];
        RegGetValueW(root, &path, &name, RRF_RT_ANY, None, Some(v.as_mut_ptr() as _), Some(&mut n)).ok().ok()?;
        v.truncate(n as usize);
        Some(v)
    }
}
/// The names of the keys under a key.
pub fn reg_keys(root: HKEY, path: &str) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k).is_ok() {
            // No key has a longer name.
            let (mut b, mut n) = ([0u16; 256], 256);
            while RegEnumKeyExW(k, out.len() as u32, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_ok() {
                out.push(String::from_utf16_lossy(&b[..n as usize]));
                n = 256;
            }
            let _ = RegCloseKey(k);
        }
    }
    out
}
pub fn reg_text(root: HKEY, path: &str, name: &str) -> Option<String> {
    let b = reg_bytes(root, path, name)?;
    Some(text(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()))
}
/// Live host backdrop blur requires Windows 11 (build 22000+).
pub fn win11() -> bool {
    reg_text(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|s| s.parse::<u32>().ok()).is_some_and(|b| b >= 22000)
}
pub fn reg_set_text(root: HKEY, path: &str, name: &str, value: &str) -> Result<()> {
    let v: Vec<u16> = value.encode_utf16().chain([0]).collect();
    unsafe { RegSetKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name), REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2).ok() }
}
pub fn reg_set_u32(root: HKEY, path: &str, name: &str, value: u32) -> Result<()> {
    unsafe { RegSetKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name), REG_DWORD.0, Some(&value as *const _ as _), 4).ok() }
}
pub fn reg_delete(root: HKEY, path: &str, name: &str) {
    unsafe {
        let _ = RegDeleteKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name));
    }
}

/// Removes a key and everything in it.
pub fn reg_delete_tree(root: HKEY, path: &str) {
    unsafe {
        let _ = RegDeleteTreeW(root, &HSTRING::from(path));
    }
}
/// The old eight-letter form of a path, which has no spaces; the path itself where there is none.
pub fn short_path(p: &std::path::Path) -> String {
    let mut b = [0u16; 1024];
    let n = unsafe { windows::Win32::Storage::FileSystem::GetShortPathNameW(&HSTRING::from(p.as_os_str()), Some(&mut b)) } as usize;
    let long = p.to_string_lossy();
    if n == 0 || n >= b.len() || !long.contains(' ') {
        long.into_owned()
    } else {
        text(&b[..n])
    }
}

/// Choices the user made in Windows that the shell follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemLook {
    pub dark: bool,
    pub transparency: bool,
    pub animations: bool,
    pub h24: bool,
    pub russian: bool,
    /// The accent colour of Windows as `0xrrggbb`. Programs with moving wallpapers can keep it in step with the picture.
    pub accent: Option<u32>,
}
pub fn system_look() -> SystemLook {
    const P: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    unsafe {
        let mut anim = BOOL(1);
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut anim as *mut _ as _), Default::default());
        let mut lang = [0u16; 85];
        windows::Win32::Globalization::GetUserDefaultLocaleName(&mut lang);
        let h24 = reg_text(HKEY_CURRENT_USER, r"Control Panel\International", "sShortTime").is_none_or(|f| f.contains('H'));
        SystemLook {
            dark: reg_u32(HKEY_CURRENT_USER, P, "SystemUsesLightTheme") != Some(1),
            transparency: reg_u32(HKEY_CURRENT_USER, P, "EnableTransparency") != Some(0),
            animations: anim.as_bool(),
            h24,
            russian: windows::Win32::Globalization::GetUserDefaultUILanguage() & 0x3ff == 0x19 || text(&lang).starts_with("ru"),
            // Kept as 0xaabbggrr.
            accent: reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\DWM", "AccentColor").map(|c| c.swap_bytes() >> 8),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub id: isize,
    pub name: String,
    /// Stable identity across disconnect/reconnect/reboot (from `QueryDisplayConfig`, falling back to `name`).
    pub key: String,
    /// Human-readable display name from EDID, or empty when Windows does not provide one.
    pub label: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
    pub primary: bool,
}

/// Turn a Windows monitor device interface path into a compact, persistent key.
pub fn stable_monitor_key(device_path: &str, gdi_name: &str) -> String {
    let p = device_path.trim();
    if !p.is_empty() {
        let p = p.strip_prefix(r"\\?\").unwrap_or(p);
        let p = p.split("#{").next().unwrap_or(p).trim();
        if !p.is_empty() {
            return p.to_owned();
        }
    }
    gdi_name.trim().to_owned()
}

/// Map GDI display names (`\\.\DISPLAY1`) to `(stable_key, friendly_name)` via CCD.
fn display_identities() -> HashMap<String, (String, String)> {
    let mut map = HashMap::new();
    unsafe {
        let (mut np, mut nm) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).ok().is_err() || np == 0 {
            return map;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None).ok().is_err() {
            return map;
        }
        paths.truncate(np as usize);
        for p in &paths {
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            src.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            src.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            src.header.adapterId = p.sourceInfo.adapterId;
            src.header.id = p.sourceInfo.id;
            if DisplayConfigGetDeviceInfo(&mut src.header) != 0 {
                continue;
            }
            let gdi = text(&src.viewGdiDeviceName);
            if gdi.is_empty() || map.contains_key(&gdi) {
                continue;
            }
            let mut tgt = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            tgt.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
            tgt.header.size = size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
            tgt.header.adapterId = p.targetInfo.adapterId;
            tgt.header.id = p.targetInfo.id;
            if DisplayConfigGetDeviceInfo(&mut tgt.header) == 0 {
                let path = text(&tgt.monitorDevicePath);
                let friendly = text(&tgt.monitorFriendlyDeviceName).trim().to_owned();
                let key = stable_monitor_key(&path, &gdi);
                map.insert(gdi, (key, friendly));
            }
        }
    }
    map
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(l.0 as *mut Vec<Monitor>);
            let mut i = MONITORINFOEXW::default();
            i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(m, &mut i as *mut _ as _).as_bool() {
                let (mut dx, mut dy) = (96, 96);
                let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
                let r = i.monitorInfo.rcMonitor;
                let name = text(&i.szDevice);
                out.push(Monitor {
                    id: m.0 as isize,
                    key: name.clone(),
                    label: String::new(),
                    name,
                    x: r.left,
                    y: r.top,
                    w: r.right - r.left,
                    h: r.bottom - r.top,
                    scale: dx as f32 / 96.0,
                    primary: i.monitorInfo.dwFlags & 1 != 0,
                });
            }
            true.into()
        }
    }
    let mut v: Vec<Monitor> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut v as *mut _ as isize));
    }
    let ids = display_identities();
    for m in &mut v {
        if let Some((key, label)) = ids.get(&m.name) {
            m.key = key.clone();
            m.label = label.clone();
        }
    }
    v.sort_by_key(|m| (!m.primary, m.x, m.y));
    v
}
/// Work area `(x, y, w, h)` of a monitor, excluding the visible Windows taskbar and docked bars.
pub fn work_area(monitor: isize) -> Option<(i32, i32, i32, i32)> {
    if monitor == 0 {
        return None;
    }
    unsafe {
        let mut i = MONITORINFO::default();
        i.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(HMONITOR(monitor as _), &mut i).as_bool() {
            let r = i.rcWork;
            return Some((r.left, r.top, r.right - r.left, r.bottom - r.top));
        }
    }
    None
}
pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}
/// Whether the mouse cursor is currently shown (not hidden by a game or suppressed).
pub fn cursor_visible() -> bool {
    let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    unsafe { GetCursorInfo(&mut info).is_ok() && info.flags.0 & CURSOR_SHOWING.0 != 0 }
}
/// Current cursor clipping rectangle `(left, top, right, bottom)` in screen pixels.
pub fn cursor_clip() -> Option<(i32, i32, i32, i32)> {
    let mut r = RECT::default();
    unsafe { GetClipCursor(&mut r).ok()? };
    Some((r.left, r.top, r.right, r.bottom))
}
/// Whether any mouse button is currently held down, regardless of focus.
pub fn mouse_button_down() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
        .into_iter()
        .any(|k| unsafe { GetAsyncKeyState(k.0 as i32) < 0 })
}
/// Whether a key was pressed since this was last asked, whoever has the keyboard.
pub fn pressed(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) != 0 }
}
pub fn monitor_at(x: i32, y: i32) -> isize {
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST).0 as isize }
}

/// Open anything the shell can open: a path, a link, `ms-settings:` pages.
pub fn open(target: &str) -> bool {
    run(target, "", false)
}
pub fn run(target: &str, args: &str, admin: bool) -> bool {
    let dir = std::path::Path::new(target).parent().filter(|p| p.is_dir()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    unsafe {
        let r = ShellExecuteW(None, if admin { w!("runas") } else { w!("open") }, &HSTRING::from(target), &HSTRING::from(args), &HSTRING::from(dir), SW_SHOWNORMAL);
        r.0 as isize > 32
    }
}
/// Open a file with the program that changes such files.
pub fn edit(path: &str) -> bool {
    unsafe { ShellExecuteW(None, w!("edit"), &HSTRING::from(path), None, None, SW_SHOWNORMAL).0 as isize > 32 }
}
/// Show a file selected in its folder.
pub fn reveal(path: &str) {
    run("explorer.exe", &format!("/select,\"{path}\""), false);
}
/// Windows system directory (e.g. `C:\Windows\System32`), cached once.
pub fn system_dir() -> &'static std::path::Path {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let mut buf = [0u16; 260];
        let n = unsafe { windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut buf)) } as usize;
        if n > 0 && n < buf.len() {
            PathBuf::from(String::from_utf16_lossy(&buf[..n]))
        } else {
            PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join("System32")
        }
    })
}
/// Full path to a file inside the Windows system folder (for `.msc` consoles, etc.).
pub fn system_file(name: &str) -> String {
    system_dir().join(name).to_string_lossy().into_owned()
}
/// Cheap check for Windows Terminal's App Execution Alias without spawning processes.
pub fn has_windows_terminal() -> bool {
    std::env::var_os("LOCALAPPDATA")
        .map(|d| PathBuf::from(d).join(r"Microsoft\WindowsApps\wt.exe"))
        .is_some_and(|p| std::fs::symlink_metadata(p).is_ok())
}
/// Open the standard Windows "Run" dialog (`Shell.Application` -> `FileRun`), without key simulation.
pub fn run_dialog() {
    let _ = std::thread::Builder::new().name("run-dialog".into()).stack_size(512 * 1024).spawn(|| unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let ok = (|| -> Result<()> {
            let shell: IShellDispatch = CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER)?;
            shell.FileRun()
        })()
        .is_ok();
        if com.is_ok() {
            CoUninitialize();
        }
        if !ok {
            let _ = open("shell:::{2559a1f3-21d7-11d4-bdaf-00c04f60b9f0}");
        }
    });
}

/// Ask Windows for the right to bring a window forward. It is granted to whoever sent the last input.
pub fn earn_foreground() {
    unsafe {
        SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
    }
}

pub fn thread(name: &str, f: impl FnOnce() + Send + 'static) {
    let r = std::thread::Builder::new().name(name.into()).stack_size(512 * 1024).spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        f();
    });
    if let Err(e) = r {
        eprintln!("cannot start a thread: {e}");
    }
}

pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 1024], 1024u32);
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        r.ok()?;
        Some(String::from_utf16_lossy(&b[..n as usize]))
    }
}
/// SHA-256 in small hexadecimal letters; empty if Windows cannot say.
pub fn sha256(b: &[u8]) -> String {
    use windows::Win32::Security::Cryptography::*;
    let mut sum = [0u8; 32];
    let ok = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, b, &mut sum) }.is_ok();
    sum.iter().filter(|_| ok).map(|b| format!("{b:02x}")).collect()
}
pub fn file_stem(path: &str) -> String {
    std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Seconds since the last key press or mouse move.
pub fn idle_seconds() -> u32 {
    unsafe {
        let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        let _ = GetLastInputInfo(&mut i);
        windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(i.dwTime) / 1000
    }
}

pub fn user_name() -> String {
    use windows::Win32::Security::Authentication::Identity::*;
    unsafe {
        let (mut b, mut n) = ([0u16; 256], 256u32);
        if GetUserNameExW(NameDisplay, Some(PWSTR(b.as_mut_ptr())), &mut n) && n > 0 {
            return text(&b);
        }
    }
    std::env::var("USERNAME").unwrap_or_default()
}

/// Unique identifier of the current Windows logon session (`AuthenticationId`).
/// Stays constant across sleep, lock/unlock and bar reloads; changes on every reboot or sign-in.
pub fn logon_session_id() -> u64 {
    use windows::Win32::Security::*;
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return 0;
        }
        let mut stats = TOKEN_STATISTICS::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenStatistics,
            Some(&mut stats as *mut _ as _),
            size_of::<TOKEN_STATISTICS>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        if !ok {
            return 0;
        }
        ((stats.AuthenticationId.HighPart as u32 as u64) << 32) | (stats.AuthenticationId.LowPart as u64)
    }
}

pub mod session {
    //! Lock, sleep, sign out, restart, shut down.
    use windows::core::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::Security::*;
    use windows::Win32::System::Power::*;
    use windows::Win32::System::Shutdown::*;
    use windows::Win32::System::Threading::*;

    pub fn lock() {
        unsafe {
            let _ = LockWorkStation();
        }
    }
    pub fn sign_out() {
        unsafe {
            let _ = ExitWindowsEx(EWX_LOGOFF, SHTDN_REASON_FLAG_PLANNED);
        }
    }
    fn allow() -> Result<()> {
        unsafe {
            let mut t = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut t)?;
            let mut p = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
            LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut p.Privileges[0].Luid)?;
            p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            let r = AdjustTokenPrivileges(t, false, Some(&p), 0, None, None);
            let _ = CloseHandle(t);
            r
        }
    }
    pub fn sleep() {
        let _ = allow();
        std::thread::spawn(|| unsafe { SetSuspendState(false, false, false) });
    }
    pub fn restart() {
        let _ = allow();
        unsafe {
            let _ = ExitWindowsEx(EWX_REBOOT | EWX_RESTARTAPPS, SHTDN_REASON_FLAG_PLANNED);
        }
    }
    pub fn shut_down() {
        let _ = allow();
        unsafe {
            let _ = ExitWindowsEx(EWX_POWEROFF | EWX_HYBRID_SHUTDOWN, SHTDN_REASON_FLAG_PLANNED);
        }
    }
}

/// Hand memory that was freed, but kept at hand by the heaps, back to the system.
pub fn give_back() {
    use windows::Win32::System::Memory::*;
    use windows::Win32::System::SystemServices::*;
    let how = HEAP_OPTIMIZE_RESOURCES_INFORMATION { Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, Flags: 0 };
    unsafe {
        let _ = HeapSetInformation(None, HeapOptimizeResources, Some(&how as *const _ as _), size_of_val(&how));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sums() {
        assert_eq!(super::sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn stable_monitor_key_strips_prefix_and_guid_and_falls_back() {
        let path = r"\\?\DISPLAY#DELA1D1#5&1a2b3c4&0&UID4352#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        assert_eq!(super::stable_monitor_key(path, r"\\.\DISPLAY2"), "DISPLAY#DELA1D1#5&1a2b3c4&0&UID4352");
        assert_eq!(super::stable_monitor_key(path, r"\\.\DISPLAY1"), "DISPLAY#DELA1D1#5&1a2b3c4&0&UID4352");
        assert_eq!(super::stable_monitor_key("", r"\\.\DISPLAY1"), r"\\.\DISPLAY1");
    }

    #[test]
    fn logon_session_id_is_stable_and_nonzero() {
        let a = super::logon_session_id();
        let b = super::logon_session_id();
        assert!(a != 0 && a == b);
    }
}
