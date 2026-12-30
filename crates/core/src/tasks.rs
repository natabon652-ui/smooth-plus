//! Which app buttons the bar shows, and matching windows to apps.

/// The app that is also the desktop.
pub const EXPLORER: &str = "Microsoft.Windows.Explorer";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Task {
    pub id: String,
    pub windows: Vec<isize>,
    pub pinned: bool,
}

/// `order` is the user's arrangement and survives between calls; new apps go to its end.
/// `windows` are `(window, app id)`, front to back.
pub fn arrange(order: &mut Vec<String>, pins: &[String], windows: &[(isize, String)], hidden: &[String]) -> Vec<Task> {
    let mut seen = std::collections::HashSet::new();
    order.retain(|id| (pins.contains(id) || windows.iter().any(|w| w.1 == *id)) && seen.insert(id.clone()));
    for p in pins {
        if !order.contains(p) {
            // After the pin before it, so that pins keep their order when nothing was moved.
            let i = pins.iter().position(|x| x == p).unwrap_or(0);
            let at = pins[..i].iter().rev().find_map(|q| order.iter().position(|o| o == q)).map_or(0, |x| x + 1);
            order.insert(at, p.clone());
        }
    }
    // Older windows are at the back.
    for (_, id) in windows.iter().rev() {
        if !order.contains(id) {
            order.push(id.clone());
        }
    }
    order.iter().filter(|id| !hidden.contains(id)).map(|id| Task { id: id.clone(), windows: windows.iter().filter(|w| w.1 == *id).map(|w| w.0).collect(), pinned: pins.contains(id) }).collect()
}

/// The window of an app to bring forward when one of its messages is clicked: the one in use, or else the
/// one that was used last. `windows` are front to back.
pub fn to_show(windows: &[isize], active: isize) -> Option<isize> {
    windows.iter().find(|w| **w == active).or(windows.first()).copied()
}

/// The app a notification is from. `id` and `name` are what it calls itself, `program` is what Windows starts when it is
/// clicked, `apps` are `(id, name, program behind the shortcut)`. Two programs can have the same name: then the one that
/// sent it counts, and it goes by its path like its windows do.
pub fn sender(id: &str, name: &str, program: &str, apps: &[(&str, &str, &str)]) -> String {
    let under = |a: &str| id.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
    let own = apps.iter().find(|a| a.0 == id).or_else(|| apps.iter().filter(|a| under(a.0)).max_by_key(|a| a.0.len()));
    if let Some(a) = own {
        return a.0.into();
    }
    let known: Vec<(&str, &str)> = apps.iter().map(|a| (a.0, a.2)).collect();
    if let Some(i) = match_app("", program, &known) {
        return known[i].0.into();
    }
    // A helper of the app lies in the same folder, or below it.
    let beside = |target: &str| target.rfind('\\').is_some_and(|i| program.get(..=i).is_some_and(|p| p.eq_ignore_ascii_case(&target[..=i])));
    let mut named = apps.iter().filter(|a| !name.is_empty() && a.1 == name);
    let app = if program.is_empty() { named.next() } else { named.clone().find(|a| beside(a.2)) };
    match app {
        Some(a) => a.0.into(),
        None if named.next().is_some() => program.into(),
        None => id.into(),
    }
}

/// What is left of `tasks` for a screen that shows only its own windows. `pins`: whether pinned apps stay without one.
pub fn only(tasks: &[Task], pins: bool, here: impl Fn(isize) -> bool) -> Vec<Task> {
    let own = tasks.iter().map(|t| Task { id: t.id.clone(), windows: t.windows.iter().copied().filter(|w| here(*w)).collect(), pinned: t.pinned });
    own.filter(|t| !t.windows.is_empty() || pins && t.pinned).collect()
}

/// Pins first and in their order, then the rest as it was. For when the pins become known after the open windows.
pub fn pins_first(order: &mut [String], pins: &[String]) {
    order.sort_by_key(|id| pins.iter().position(|p| p == id).unwrap_or(pins.len()));
}

/// Finds the installed app a window belongs to. `apps` are `(id, program behind the shortcut)`.
pub fn match_app(aumid: &str, exe: &str, apps: &[(&str, &str)]) -> Option<usize> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    if !aumid.is_empty() {
        if let Some(i) = apps.iter().position(|a| same(a.0, aumid)) {
            return Some(i);
        }
    }
    if exe.is_empty() {
        return None;
    }
    // Folder windows do not say whose they are.
    if exe.to_lowercase().ends_with("\\explorer.exe") {
        if let Some(i) = apps.iter().position(|a| same(a.0, EXPLORER)) {
            return Some(i);
        }
    }
    if let Some(i) = apps.iter().position(|a| same(a.1, exe)) {
        return Some(i);
    }
    // Launchers that update themselves: `…\Name\Update.exe` or `…\Name\Name.exe` starts `…\Name\app-1.2\Name.exe`.
    let split = |p: &str| p.rfind('\\').map(|i| (p[..=i].to_lowercase(), p[i + 1..].to_lowercase()));
    let (dir, name) = split(exe)?;
    let same_name = apps.iter().position(|a| split(a.1).is_some_and(|(d, n)| (n == "update.exe" || n == name) && dir.starts_with(&d)));
    // Games are below the folder of Steam, but they are not Steam.
    if same_name.is_some() || dir.contains("\\steamapps\\") {
        return same_name;
    }
    // Programs that leave their windows to a helper further down: `…\Steam.exe` to `…\bin\steamwebhelper.exe`,
    // `…\Name.Launcher.exe` to `…\v1.2\Name.Client.exe`.
    apps.iter().position(|a| {
        split(a.1).is_some_and(|(d, n)| {
            let own = n.trim_end_matches(".exe").trim_end_matches("launcher").trim_end_matches(['.', '-', '_', ' ']);
            own.len() > 2 && name.starts_with(own) && dir.len() > d.len() && dir.starts_with(&d)
        })
    })
}

/// Which task owns a media session? Each window supplies (task, app id, executable).
/// Some players publish only a file name. Two browser profiles can share that file.
pub fn media_owner<'a>(source: &str, windows: impl Iterator<Item = (&'a str, &'a str, &'a str)> + Clone) -> Option<&'a str> {
    if source.is_empty() {
        return None;
    }
    let same = |s: &str| source.eq_ignore_ascii_case(s);
    let mut exact = windows.clone().filter_map(|(task, app, _)| (same(app) || same(task)).then_some(task));
    if let Some(first) = exact.next() {
        return exact.all(|id| id == first).then_some(first);
    }
    let file = source.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("exe"));
    let mut by_exe = windows.filter_map(|(task, _, exe)| (same(exe) || file && exe.rsplit('\\').next().is_some_and(same)).then_some(task));
    let first = by_exe.next()?;
    by_exe.all(|id| id == first).then_some(first)
}

/// Something pinned to the Windows taskbar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shortcut {
    pub id: String,
    /// What it starts, if that is all it does. With arguments it can be anything the program does, such as a web
    /// page in a window of its own or one profile of a browser.
    pub program: String,
    /// The file of the shortcut.
    pub file: String,
}

/// The pins, with those that cannot be started exchanged for the app they stand for. That is a helper pinned
/// from its window, or a name that only the shortcut on the taskbar uses. If the program is in no list of apps, it
/// goes by its path, and if there is more to it than the program, by the shortcut. A pin that nobody recognises
/// stays as it is.
pub fn mend(pins: &[String], shortcuts: &[Shortcut], apps: &[(&str, &str)]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for p in pins {
        let known = p.starts_with("folder:") || apps.iter().any(|a| a.0 == p);
        let shortcut = shortcuts.iter().find(|s| s.id == *p);
        let exe = if p.starts_with("folder:") { "" } else if p.contains(":\\") { p } else { shortcut.map_or("", |s| &s.program) };
        let app = if known { None } else { match_app("", exe, apps) };
        let id = match app {
            Some(i) => apps[i].0,
            None if known || apps.is_empty() => p,
            None if exe.is_empty() => shortcut.map_or(p, |s| &s.file),
            None => exe,
        };
        let id = id.to_string();
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// A window that names itself like a shortcut on the taskbar belongs to that one: it is how the profiles of a browser
/// stay apart. Apps in the list keep their own names.
pub fn own_shortcut<'a>(aumid: &str, shortcuts: &'a [Shortcut], apps: &[(&str, &str)]) -> Option<&'a str> {
    let s = shortcuts.iter().find(|s| !aumid.is_empty() && s.id.eq_ignore_ascii_case(aumid))?;
    (s.program.is_empty() && !s.file.is_empty() && !apps.iter().any(|a| a.0.eq_ignore_ascii_case(aumid))).then_some(&s.file)
}

/// What a click on "Show desktop" should do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DesktopAction {
    /// Minimise these windows (front to back).
    Minimize(Vec<isize>),
    /// Restore these windows (back to front) so the front-most ends up on top.
    Restore(Vec<isize>),
    Nothing,
}

/// Decide whether to minimise open windows or restore those minimised by the previous click.
/// `windows` are `(hwnd, minimized)`, front to back.
pub fn toggle_desktop(saved: &mut Vec<isize>, windows: &[(isize, bool)]) -> DesktopAction {
    let new_open = windows.iter().any(|(h, min)| !min && !saved.contains(h));
    if !new_open {
        let still_minimized: Vec<isize> = saved.iter().copied().filter(|h| windows.iter().any(|(w, min)| w == h && *min)).collect();
        if !still_minimized.is_empty() {
            saved.clear();
            return DesktopAction::Restore(still_minimized.into_iter().rev().collect());
        }
    }
    saved.clear();
    let open: Vec<isize> = windows.iter().filter(|(_, min)| !min).map(|(h, _)| *h).collect();
    if open.is_empty() {
        DesktopAction::Nothing
    } else {
        *saved = open.clone();
        DesktopAction::Minimize(open)
    }
}

/// How an app icon on the bar matches an audio session's executable path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioApp {
    /// Bar task id (`Task.id`).
    pub id: String,
    /// Executable paths of open windows owned by this task.
    pub open_exes: Vec<String>,
    /// Program behind the installed shortcut, if known.
    pub target: String,
    /// Package or game install folder, if known.
    pub place: String,
}
impl AudioApp {
    pub fn matches(&self, session_exe: &str) -> bool {
        if session_exe.is_empty() {
            return false;
        }
        if self.open_exes.iter().any(|e| same_path(e, session_exe)) || same_path(&self.id, session_exe) {
            return true;
        }
        if self.id.eq_ignore_ascii_case(EXPLORER) && session_exe.to_lowercase().ends_with("\\explorer.exe") {
            return true;
        }
        if !self.target.is_empty() && match_app("", session_exe, &[(&self.id, &self.target)]).is_some() {
            return true;
        }
        inside_dir(&self.place, session_exe)
    }
}

fn same_path(a: &str, b: &str) -> bool {
    !a.is_empty() && !b.is_empty() && (a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase())
}
fn inside_dir(dir: &str, exe: &str) -> bool {
    let dir = dir.replace('/', "\\");
    let dir = dir.trim_end_matches('\\').to_lowercase();
    if dir.is_empty() || !dir.contains('\\') {
        return false;
    }
    let exe = exe.replace('/', "\\").to_lowercase();
    exe.strip_prefix(&dir).is_some_and(|rest| rest.starts_with('\\'))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }
    fn ids(t: &[Task]) -> String {
        t.iter().map(|t| t.id.as_str()).collect()
    }
    #[test]
    fn a_message_shows_the_window_in_use() {
        assert_eq!(to_show(&[], 7), None);
        assert_eq!(to_show(&[1, 2], 7), Some(1));
        // Already in front: that one stays, instead of the next one coming or it being put away.
        assert_eq!(to_show(&[1], 1), Some(1));
        assert_eq!(to_show(&[1, 2], 2), Some(2));
    }
    #[test]
    fn a_message_belongs_to_the_program_that_sent_it() {
        let apps = [
            ("https://example.com/discord/", "Discord", ""),
            ("com.squirrel.Discord.Discord", "Discord", r"C:\Users\a\Discord\Discord.exe"),
            ("Mail", "Mail", r"C:\Mail\Mail.exe"),
            ("Mail.Pro", "Mail Pro", r"C:\Pro\Mail.exe"),
        ];
        let dev = r"C:\DiscordPhoenix\DiscordDevelopment.exe";
        // Another program of the same name.
        assert_eq!(sender("com.discord.libdiscord", "Discord", dev, &apps), dev);
        // Its own one, and one that starts it from its folder (classic or Phoenix).
        assert_eq!(sender("com.discord.libdiscord", "Discord", r"C:\Users\a\Discord\app-1.0\Discord.exe", &apps), apps[1].0);
        assert_eq!(sender("com.discord.libdiscord", "Discord", r"C:\Users\a\Discord\phoenix-2.0.102170\Discord.exe", &apps), apps[1].0);
        let via_update = [("com.squirrel.Discord.Discord", "Discord", r"C:\Users\a\Discord\Update.exe")];
        assert_eq!(sender("com.discord.libdiscord", "Discord", r"C:\Users\a\Discord\phoenix-2.0.102170\Discord.exe", &via_update), via_update[0].0);
        assert_eq!(sender("x", "Discord", r"C:\Users\a\Discord\notify\helper.exe", &apps), apps[1].0);
        // The name it goes by comes first, then who it belongs to, and without a program the name decides.
        assert_eq!(sender("com.squirrel.Discord.Discord", "Discord", dev, &apps), apps[1].0);
        assert_eq!(sender("Mail.Pro.Inbox", "", "", &apps), "Mail.Pro");
        assert_eq!(sender("y", "Mail", "", &apps), "Mail");
        assert_eq!(sender("y", "Nobody", r"C:\Else\n.exe", &apps), "y");
    }
    #[test]
    fn pins_first_then_open_ones() {
        let mut o = vec![];
        let w = [(1, "x".to_string()), (2, "b".into()), (3, "y".into()), (4, "x".into())];
        let t = arrange(&mut o, &s(&["a", "b"]), &w, &[]);
        assert_eq!(ids(&t), "abxy");
        assert_eq!((t[2].windows.as_slice(), t[2].pinned, t[0].windows.len()), (&[1, 4][..], false, 0));
        // Moved by the user: the arrangement holds, a closed app leaves, a new pin finds its place.
        o = s(&["x", "a", "b", "y"]);
        let t = arrange(&mut o, &s(&["a", "c", "b"]), &w[..2], &[]);
        assert_eq!(ids(&t), "xacb");
        assert_eq!(ids(&arrange(&mut o, &s(&["a"]), &w, &s(&["x"]))), "aby");
    }
    #[test]
    fn a_screen_with_only_its_own_windows() {
        let w = [(1, "x".to_string()), (2, "b".into()), (3, "y".into()), (4, "x".into())];
        let all = arrange(&mut vec![], &s(&["a", "b"]), &w, &[]);
        let there = only(&all, false, |h| h == 3 || h == 4);
        assert_eq!(ids(&there), "xy");
        assert_eq!(there[0].windows, [4], "not the one on the other screen");
        let main = only(&all, true, |h| h == 1);
        assert_eq!((ids(&main).as_str(), main[1].windows.len()), ("abx", 0), "pins stay, without a mark");
    }
    #[test]
    fn a_helper_belongs_to_its_app() {
        let apps = [("Steam", r"C:\Steam\steam.exe"), ("Vpn", r"C:\P\Vpn\Vpn.Launcher.exe"), ("Go", r"C:\P\go.exe")];
        assert_eq!(match_app("", r"C:\Steam\bin\cef\steamwebhelper.exe", &apps), Some(0));
        assert_eq!(match_app("", r"C:\P\Vpn\v5.1\Vpn.Client.exe", &apps), Some(1));
        assert_eq!(match_app("", r"C:\Steam\steamapps\common\World\steamworld.exe", &apps), None, "a game is not Steam");
        assert_eq!(match_app("", r"C:\Steam\steamreport.exe", &apps), None, "next to the app, not below it");
        assert_eq!(match_app("", r"C:\P\Other\gopher.exe", &apps), None, "too short a name to go by");
    }
    #[test]
    fn pins_that_cannot_be_started_are_exchanged() {
        let apps = [("Edge", r"C:\Edge\msedge.exe"), ("Steam", r"C:\Steam\steam.exe"), ("Vpn", r"C:\P\Vpn\Vpn.Launcher.exe")];
        let shortcuts = [("Vpn.Taskbar", r"C:\P\Vpn\Vpn.Launcher.exe"), ("Only.Pinned", r"D:\only.exe"), ("Edge", r"C:\old.exe")];
        let shortcuts = shortcuts.map(|(id, exe)| Shortcut { id: id.into(), program: exe.into(), file: format!(r"C:\Pins\{id}.lnk") });
        let pins = s(&["Edge", r"C:\Steam\bin\cef\steamwebhelper.exe", "Vpn.Taskbar", "Gone", r"C:\other.exe", "Steam", "Only.Pinned"]);
        let good = mend(&pins, &shortcuts, &apps);
        assert_eq!(good, s(&["Edge", "Steam", "Vpn", "Gone", r"C:\other.exe", r"D:\only.exe"]));
        assert_eq!(mend(&good, &shortcuts, &apps), good);
        assert_eq!(mend(&pins, &shortcuts, &[]), pins, "before the apps are known");
    }
    #[test]
    fn profiles_of_a_browser_stay_apart() {
        let apps = [("Browser", r"C:\B\browser.exe")];
        let own = |n: u8| Shortcut { id: format!("Browser.UserData.Profile{n}"), program: String::new(), file: format!(r"C:\Pins\{n}\Browser.lnk") };
        let shortcuts = [own(1), own(2), Shortcut { id: "Browser".into(), program: String::new(), file: r"C:\Pins\Browser.lnk".into() }];
        let pins = s(&["Browser.UserData.Profile1", "Browser", "Browser.UserData.Profile2"]);
        assert_eq!(mend(&pins, &shortcuts, &apps), s(&[r"C:\Pins\1\Browser.lnk", "Browser", r"C:\Pins\2\Browser.lnk"]));
        assert_eq!(own_shortcut("Browser.UserData.Profile2", &shortcuts, &apps), Some(r"C:\Pins\2\Browser.lnk"));
        assert_eq!(own_shortcut("Browser", &shortcuts, &apps), None, "an app of its own");
        assert_eq!(own_shortcut("", &shortcuts, &apps), None);
        assert_eq!(own_shortcut("Browser.UserData.Profile3", &shortcuts, &apps), None);
    }
    #[test]
    fn pins_that_come_late_still_lead() {
        let w = [(1, "c".to_string()), (2, "x".into()), (3, "a".into())];
        let mut o = vec![];
        arrange(&mut o, &[], &w, &[]);
        let pins = s(&["a", "b", "c"]);
        pins_first(&mut o, &pins);
        assert_eq!(ids(&arrange(&mut o, &pins, &w, &[])), "abcx");
    }
    #[test]
    fn media_owner_needs_one_task_even_with_several_windows() {
        let work = ("work.lnk", "Browser.Work", r"C:\Apps\Browser.exe");
        let home = ("home.lnk", "Browser.Home", work.2);
        let windows = [work, home, work];
        assert_eq!(media_owner("browser.WORK", windows.into_iter()), Some("work.lnk"));
        assert_eq!(media_owner("browser.exe", windows.into_iter()), None);
        assert_eq!(media_owner(work.2, windows.into_iter()), None);
        assert_eq!(media_owner("BROWSER.exe", [work, work].into_iter()), Some("work.lnk"));
        assert_eq!(media_owner("", [("task", "", "")].into_iter()), None);
    }

    #[test]
    fn whose_window() {
        let apps = [
            ("Brave", r"C:\Brave\brave.exe"),
            ("Discord.Discord", r"C:\L\Discord\Update.exe"),
            ("Edge", r"C:\Edge\msedge.exe"),
            ("Kit", r"C:\Windows\explorer.exe"),
            ("Microsoft.Windows.Explorer", ""),
        ];
        assert_eq!(match_app("", r"C:\Windows\Explorer.EXE", &apps), Some(4));
        assert_eq!(match_app("brave", r"C:\other.exe", &apps), Some(0));
        assert_eq!(match_app("", r"c:\edge\MSEDGE.exe", &apps), Some(2));
        assert_eq!(match_app("", r"C:\L\Discord\app-1.0\Discord.exe", &apps), Some(1));
        assert_eq!(match_app("", r"C:\L\Discord\phoenix-2.0.102170\Discord.exe", &apps), Some(1));
        let apps = [("Discord.Discord", r"C:\L\Discord\Discord.exe")];
        assert_eq!(match_app("", r"C:\L\discord\app-1.0\Discord.exe", &apps), Some(0));
        assert_eq!(match_app("", r"C:\L\discord\phoenix-2.0.102170\Discord.exe", &apps), Some(0));
        assert_eq!(mend(&[r"C:\L\Discord\phoenix-2.0.102170\Discord.exe".into()], &[], &apps), s(&["Discord.Discord"]));
        assert_eq!(match_app("", r"C:\L\Discord\app-1.0\Tool.exe", &apps), None);
        assert_eq!(match_app("Unknown", r"C:\L\tool.exe", &apps), None);
        assert_eq!(match_app("", "", &[("a", "")]), None);
    }

    #[test]
    fn audio_app_matches_only_its_own_sessions() {
        let discord = AudioApp {
            id: "com.squirrel.Discord.Discord".into(),
            open_exes: vec![],
            target: r"C:\Users\a\Discord\Update.exe".into(),
            place: String::new(),
        };
        assert!(discord.matches(r"C:\Users\a\Discord\app-1.0\Discord.exe"));
        assert!(discord.matches(r"C:\Users\a\Discord\phoenix-2.0.102170\Discord.exe"));
        let discord_exe = AudioApp { target: r"C:\Users\a\Discord\Discord.exe".into(), ..discord.clone() };
        assert!(discord_exe.matches(r"C:\Users\a\Discord\phoenix-2.0.102170\Discord.exe"));
        assert!(!discord.matches(r"C:\DiscordPhoenix\DiscordDevelopment.exe"));
        assert!(!discord.matches(""));

        let steam = AudioApp {
            id: "Valve.Steam".into(),
            open_exes: vec![r"C:\Steam\steam.exe".into()],
            target: r"C:\Steam\steam.exe".into(),
            place: String::new(),
        };
        assert!(steam.matches(r"c:\steam\STEAM.EXE"));
        assert!(steam.matches(r"C:\Steam\bin\cef\steamwebhelper.exe"));
        assert!(!steam.matches(r"C:\Steam\steamapps\common\Portal 2\portal2.exe"));

        let uwp = AudioApp {
            id: "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into(),
            open_exes: vec![],
            target: String::new(),
            place: r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.2.3".into(),
        };
        assert!(uwp.matches(r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.2.3\Spotify.exe"));
        assert!(!uwp.matches(r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.2.30\Spotify.exe"));

        let game = AudioApp {
            id: "steam://rungameid/620".into(),
            open_exes: vec![],
            target: String::new(),
            place: r"D:\Игры\Портал".into(),
        };
        assert!(game.matches(r"d:\игры\портал\bin\portal2.exe"));
        assert!(!game.matches(r"d:\игры\портал2\portal2.exe"));

        let standalone = AudioApp {
            id: r"D:\Tools\Player.exe".into(),
            open_exes: vec![],
            target: String::new(),
            place: r"C:\".into(),
        };
        assert!(standalone.matches(r"d:\tools\player.exe"));
        assert!(!standalone.matches(r"C:\Windows\notepad.exe"), "a drive root never matches");

        let explorer = AudioApp { id: EXPLORER.into(), open_exes: vec![], target: String::new(), place: String::new() };
        assert!(explorer.matches(r"C:\Windows\Explorer.EXE"));
        assert!(!explorer.matches(r"C:\Windows\notepad.exe"));
    }

    #[test]
    fn show_desktop_minimises_open_windows_and_restores_them_in_order() {
        let mut saved = vec![];
        // A (front), B (middle), C (already minimised).
        assert_eq!(toggle_desktop(&mut saved, &[(1, false), (2, false), (3, true)]), DesktopAction::Minimize(vec![1, 2]));
        assert_eq!(saved, vec![1, 2]);
        // Second click restores back-to-front and leaves C minimised.
        assert_eq!(toggle_desktop(&mut saved, &[(1, true), (2, true), (3, true)]), DesktopAction::Restore(vec![2, 1]));
        assert!(saved.is_empty());
        // If a stubborn window refused to minimise, second click still restores the ones that did.
        assert_eq!(toggle_desktop(&mut saved, &[(1, false), (2, false)]), DesktopAction::Minimize(vec![1, 2]));
        assert_eq!(toggle_desktop(&mut saved, &[(1, false), (2, true)]), DesktopAction::Restore(vec![2]));
        // Opening a new window resets the toggle and minimises the new window instead of restoring old ones.
        assert_eq!(toggle_desktop(&mut saved, &[(1, false), (2, false)]), DesktopAction::Minimize(vec![1, 2]));
        assert_eq!(toggle_desktop(&mut saved, &[(4, false), (1, true), (2, true)]), DesktopAction::Minimize(vec![4]));
        assert_eq!(saved, vec![4]);
        // If saved windows closed in the meantime, nothing happens.
        assert_eq!(toggle_desktop(&mut saved, &[(3, true)]), DesktopAction::Nothing);
        assert!(saved.is_empty());
    }
}
