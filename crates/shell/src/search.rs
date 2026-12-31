//! What typing in Start finds.
use crate::state::*;
use crate::ui::g;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::{calc, quickadd, search};

/// Pages of Windows settings people look for, with words they might type.
const PAGES: &[(&str, &str, char)] = &[
    ("Display", "ms-settings:display", g::SCREEN),
    ("Sound", "ms-settings:sound", g::SPEAKER),
    ("Bluetooth and devices", "ms-settings:bluetooth", g::BLUETOOTH),
    ("Wi-Fi", "ms-settings:network-wifi", g::WIFI[4]),
    ("Network and internet", "ms-settings:network", g::NETWORK),
    ("Wallpaper", "ms-settings:personalization-background", g::PICTURE),
    ("Colours", "ms-settings:personalization-colors", g::BRUSH),
    ("Installed apps", "ms-settings:appsfeatures", g::APPS),
    ("Default apps", "ms-settings:defaultapps", g::APPS),
    ("Startup apps", "ms-settings:startupapps", g::APPS),
    ("Windows Update", "ms-settings:windowsupdate", g::RESTART),
    ("Power and sleep", "ms-settings:powersleep", g::POWER),
    ("Storage", "ms-settings:storagesense", g::DISK),
    ("Mouse", "ms-settings:mousetouchpad", g::SETTINGS),
    ("Keyboard", "ms-settings:easeofaccess-keyboard", g::KEYBOARD),
    ("Language and region", "ms-settings:regionlanguage", g::GLOBE),
    ("Date and time", "ms-settings:dateandtime", g::CLOCK),
    ("Printers and scanners", "ms-settings:printers", g::FILE),
    ("Accounts", "ms-settings:yourinfo", g::PERSON),
    ("Privacy and security", "ms-settings:privacy", g::SHIELD),
    ("Windows Security", "windowsdefender:", g::SHIELD),
    ("Night light", "ms-settings:nightlight", g::NIGHT),
    ("Taskbar", "ms-settings:taskbar", g::APPS),
    ("About this PC", "ms-settings:about", g::INFO),
];

fn hit(title: &str, sub: &str, icon: IconRef, kind: &'static str, act: Act, score: i32) -> Hit {
    Hit { title: title.into(), sub: sub.into(), icon, act, kind, more: vec![], score, key: None }
}

fn ranked(st: &State, query: &str, key: String, mut h: Hit) -> Hit {
    if st.cfg.search.remember {
        h.score += st.search_history.bonus(query, &key, st.now);
    }
    h.key = Some(key);
    h
}

pub fn app_hit(st: &State, id: &str, score: i32) -> Hit {
    let key = st.cfg.bar.icons.get(id).cloned().unwrap_or(id.into());
    let game = id.starts_with("steam:");
    let mut h = hit(&st.app_name(id), "", IconRef::App(key), if game { tr("Game") } else { tr("App") }, Act::Launch(id.into()), score);
    h.more = with_app(st, id).concat();
    h
}
/// Where the program of an app is.
pub fn place(st: &State, id: &str) -> Option<(char, &'static str, Act)> {
    let a = st.app(id);
    let act = match a {
        // A pinned program goes by its path.
        None if id.contains(":\\") => Act::Reveal(id.into()),
        Some(a) if a.target.contains(":\\") => Act::Reveal(a.target.clone()),
        Some(a) if !a.place.is_empty() => Act::Url(a.place.clone()),
        _ => return None,
    };
    Some((g::FOLDER, tr("Open file location"), act))
}
pub fn start_pin(st: &State, id: &str) -> (char, &'static str, Act) {
    if crate::views::start::is_pinned(st, id) {
        (g::UNPIN, tr("Unpin from Start"), Act::StartPin(id.into(), false))
    } else {
        (g::PIN, tr("Pin to Start"), Act::StartPin(id.into(), true))
    }
}

/// What else can be done with an app: to run it, to have it at hand, to be rid of it.
pub fn with_app(st: &State, id: &str) -> [Vec<(char, &'static str, Act)>; 3] {
    let mut run = vec![];
    if !id.starts_with("steam:") {
        run.push((g::SHIELD, tr("Run as administrator"), Act::Admin(id.into())));
    }
    run.extend(place(st, id));
    if let Some((family, _)) = id.split_once('!') {
        run.push((g::SETTINGS, tr("App settings"), Act::Url(format!("ms-settings:appsfeatures-app?{family}"))));
    }
    let mut v = vec![start_pin(st, id)];
    let bar = st.pins().iter().any(|p| p == id);
    v.push(if bar { (g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.into())) } else { (g::PIN, tr("Pin to the bar"), Act::Pin(id.into())) });
    let gone = match st.app(id).map_or(&Remove::No, |a| &a.remove) {
        Remove::No => vec![],
        // Steam asks by itself, and the list of Windows has a button of its own.
        Remove::Steam(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Uninstall(id.into()))],
        Remove::List => vec![(g::DELETE, tr("Uninstall…"), Act::Url("ms-settings:appsfeatures".into()))],
        Remove::Package(_) | Remove::Entry(_) => vec![(
            g::DELETE,
            tr("Uninstall…"),
            if st.cfg.confirm.uninstall { Act::Open(What::Menu(Menu::Uninstall(id.into()))) } else { Act::Uninstall(id.into()) },
        )],
    };
    [run, v, gone]
}
/// After something was pinned or unpinned, with the results still on the screen.
pub fn pins_changed(st: &mut State) {
    let more: Vec<_> = st.results.iter().map(|h| if let Act::Launch(id) = &h.act { Some(with_app(st, id).concat()) } else { None }).collect();
    for (h, more) in st.results.iter_mut().zip(more) {
        h.more = more.unwrap_or(std::mem::take(&mut h.more));
    }
}
pub fn file_hit(st: &State, query: &str, f: &smooth_platform::files::Hit) -> Hit {
    let dir = std::path::Path::new(&f.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut h = hit(&f.name, &dir, IconRef::File(f.path.clone()), if f.folder { tr("Folder") } else { tr("File") }, Act::Url(f.path.clone()), 60);
    h.more = vec![(g::FOLDER, tr("Show in folder"), Act::Reveal(f.path.clone())), (g::COPY, tr("Copy the path"), Act::Copy(f.path.clone()))];
    ranked(st, query, format!("file:{}", f.path), h)
}

fn commands(st: &State) -> impl Iterator<Item = (&'static str, char, Act)> + '_ {
    let commands: [(&'static str, char, Act); 15] = [
        ("Notes", g::NOTE, Act::Open(What::Notes)),
        ("New note", g::NOTE, Act::Memo(crate::notes::Action::New)),
        ("Settings", g::SETTINGS, Act::Open(What::Settings(Page::General))),
        ("Lock", g::LOCK, st.session_act(Session::Lock)),
        ("Sleep", g::MOON, st.session_act(Session::Sleep)),
        ("Restart", g::RESTART, st.session_act(Session::Restart)),
        ("Shut down", g::POWER, st.session_act(Session::ShutDown)),
        ("Sign out", g::SIGN_OUT, st.session_act(Session::SignOut)),
        ("Focus", g::FOCUS, Act::Focus),
        ("Quick settings", g::SETTINGS, Act::Open(What::Quick(Quick::Main))),
        ("Screenshot", g::PICTURE, Act::Url("ms-screenclip:".into())),
        ("Clipboard", g::STASH, Act::Open(What::Clips)),
        ("Colour picker", g::PICKER, Act::ColorPicker),
        ("Task Manager", g::SPEED, Act::Url("taskmgr.exe".into())),
        ("Weather", g::SUN, Act::Open(What::Weather)),
    ];
    commands.into_iter().filter(|(name, ..)| *name != "Weather" || st.weather.is_some())
}

fn is_web_key(key: &str) -> bool {
    key.starts_with("web:") || key.starts_with("url:") || key.starts_with("shortcut:")
}

fn web_search(st: &State, q: &str) -> Hit {
    let q = search::single_spaces(q);
    let e = st.cfg.search.engine;
    let mut h = hit(&q, &format!("{} {}", tr("Search with"), e.name()), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(e.url(&q)), 40);
    h.key = Some(format!("web:{q}"));
    h
}

fn shortcut_hit(q: &str, name: &str, rest: &str, url: String, score: i32) -> Hit {
    let q = search::single_spaces(q);
    let mut h = hit(&format!("{name}: {rest}"), "", IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(url), score);
    h.key = Some(format!("shortcut:{q}"));
    h
}

fn url_hit(q: &str, url: String, score: i32) -> Hit {
    let q = q.trim();
    let mut h = hit(q, tr("Open in the browser"), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(url), score);
    h.key = Some(format!("url:{q}"));
    h
}

/// Resolve against today's apps, sets, command confirmations, language and search engine.
fn resolve(st: &State, key: &str, folder: bool) -> Option<Hit> {
    let (kind, id) = key.split_once(':')?;
    let lower = id.to_lowercase();
    let mut h = match kind {
        "app" => {
            let app = st.app(id).or_else(|| st.apps.iter().find(|a| a.id.to_lowercase() == lower))?;
            return Some(ranked(st, "", format!("app:{}", app.id), app_hit(st, &app.id, 0)));
        }
        "set" => {
            let name = st.cfg.sets.keys().find(|n| n.to_lowercase() == lower)?;
            let h = hit(name, "", IconRef::Glyph(g::WINDOW), tr("App set"), Act::RunSet(name.clone()), 0);
            return Some(ranked(st, "", format!("set:{name}"), h));
        }
        "file" if std::path::Path::new(id).is_absolute() => {
            let name = std::path::Path::new(id).file_name()?.to_string_lossy().into_owned();
            return Some(file_hit(st, "", &smooth_platform::files::Hit { name, path: id.into(), folder }));
        }
        "web" => return Some(web_search(st, id)),
        "url" => {
            let clean = id.trim();
            let u = search::as_url(clean)?;
            return Some(url_hit(clean, u, 0));
        }
        "shortcut" => {
            let clean = search::single_spaces(id);
            let (name, url) = search::shortcut(&clean)?;
            let rest = clean.split_once(' ').map_or("", |(_, r)| r);
            return Some(shortcut_hit(&clean, name, rest, url, 0));
        }
        "page" => {
            let &(name, url, glyph) = PAGES.iter().find(|(_, url, _)| url.eq_ignore_ascii_case(id))?;
            hit(tr(name), "", IconRef::Glyph(glyph), tr("Settings"), Act::Url(url.into()), 0)
        }
        "cmd" if id == "restore-session" && !st.history.previous_windows().is_empty() => {
            hit(tr("Restore previous windows"), "", IconRef::Glyph(g::RESTART), tr("Command"), Act::RestoreSession, 0)
        }
        "cmd" => {
            let (name, glyph, act) = commands(st).find(|(name, ..)| name.eq_ignore_ascii_case(id))?;
            if matches!(name, "Notes" | "New note") {
                return None;
            }
            return Some(ranked(st, "", format!("cmd:{name}"), hit(tr(name), "", IconRef::Glyph(glyph), tr("Command"), act, 0)));
        }
        _ => return None,
    };
    h.key = Some(key.into());
    Some(h)
}

pub fn seed(st: &mut State) -> bool {
    if !st.cfg.search.remember || st.search_history.recents.is_some() {
        return false;
    }
    let mut history = std::mem::take(&mut st.search_history);
    let changed = history.seed(|key| {
        // The first app scan may still be in flight.
        if st.apps.is_empty() && key.starts_with("app:") {
            return Some(key.into());
        }
        resolve(st, key, false)?.key
    });
    st.search_history = history;
    changed
}

pub fn recents(st: &State) -> Vec<Hit> {
    if !st.cfg.search.remember {
        return vec![];
    }
    st.search_history.recent().iter().filter_map(|r| resolve(st, &r.key, r.folder)).collect()
}

pub fn record(st: &mut State, h: &Hit) -> bool {
    let Some(key) = h.key.as_deref() else { return false };
    if !st.cfg.search.remember || matches!(key, "cmd:Notes" | "cmd:New note") {
        return false;
    }
    let q = st.draft(Field::Search).to_owned();
    let seeded = seed(st);
    // Reopening a recent item only changes its position. Web addresses, shortcuts and queries never affect ranking.
    let ranked = !is_web_key(key) && st.search_history.record(&q, key, st.now);
    let folder = matches!(h.icon, IconRef::File(_)) && h.kind == tr("Folder");
    st.search_history.remember(key, folder) || ranked || seeded
}

/// Everything that can be answered at once. Files arrive later, from `file_hit`.
pub fn results(st: &State, query: &str) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() {
        return vec![];
    }
    let mut v = vec![];
    if let Some(x) = calc::eval(q) {
        let s = calc::show(x);
        v.push(hit(&s, q, IconRef::Glyph(g::CALC), tr("Result"), Act::Copy(s.replace(' ', "")), 1000));
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.len() > 1 && ["timer", "minutnik"].contains(&words[0].to_lowercase().as_str()) {
        if let Some(s) = quickadd::duration(&words[1..].join(" ")) {
            v.push(hit(&format!("{} {}", tr("Timer"), smooth_core::date::exact(s)), "", IconRef::Glyph(g::TIMER), tr("Command"), Act::Timer(s), 990));
        }
    }
    let norm = search::single_spaces(q);
    if let Some((name, url)) = search::shortcut(&norm) {
        let rest = norm.split_once(' ').map_or("", |(_, r)| r);
        v.push(shortcut_hit(&norm, name, rest, url, 950));
    }
    if !st.history.previous_windows().is_empty() {
        let label = tr("Restore previous windows");
        if let Some(s) = search::score(q, label).max(search::score(q, "Restore previous windows")) {
            let sub = smooth_core::i18n::plural(st.history.previous_windows().len() as u64, "window", "windows", ["окно", "окна", "окон"]);
            v.push(ranked(st, q, "cmd:restore-session".into(), hit(label, &sub, IconRef::Glyph(g::RESTART), tr("Command"), Act::RestoreSession, s + 20)));
        }
    }
    for (name, set) in &st.cfg.sets {
        if let Some(s) = search::score(q, name) {
            let sub = set.hotkey().map_or_else(
                || smooth_core::i18n::plural(set.apps.len() as u64, "app", "apps", ["программа", "программы", "программ"]),
                |hk| hk.label(),
            );
            v.push(ranked(st, q, format!("set:{name}"), hit(name, &sub, IconRef::Glyph(g::WINDOW), tr("App set"), Act::RunSet(name.clone()), s + 40)));
        }
    }
    for a in &st.apps {
        if let Some(s) = search::score(q, &a.name) {
            // Something already open or pinned is more likely to be meant.
            let known = st.tasks.iter().any(|t| t.id == a.id) as i32 * 25;
            v.push(ranked(st, q, format!("app:{}", a.id), app_hit(st, &a.id, s + known)));
        }
    }
    if q.chars().count() >= 3 {
        let query = q.to_lowercase().replace('ё', "е");
        let below_apps = v.iter().filter(|h| matches!(h.act, Act::Launch(_))).map(|h| h.score - 1).min().unwrap_or(450);
        for (i, setting) in crate::views::settings::matches(st, q).iter().filter(|s| {
            let title = s.title.to_lowercase().replace('ё', "е");
            query.split_whitespace().all(|word| title.contains(word))
        }).take(2).enumerate() {
            let score = below_apps.min(450) - i as i32;
            v.push(hit(&setting.title, &setting.path, IconRef::Glyph(g::SETTINGS), tr("Settings"), setting.act(), score));
        }
    }
    // A note hit never goes through ranked(): neither the query nor the title is a history key.
    for n in st.notebook.find(q).into_iter().take(3) {
        let title: String = n.title().chars().take(120).collect();
        v.push(hit(&title, tr("Notes"), IconRef::Glyph(g::NOTE), tr("Notes"), Act::Memo(crate::notes::Action::Open(n.id)), 620));
    }
    for (name, glyph, act) in commands(st) {
        if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)) {
            v.push(ranked(st, q, format!("cmd:{name}"), hit(tr(name), smooth_core::NAME, IconRef::Glyph(glyph), tr("Command"), act, s - 30)));
        }
    }
    for (name, url, glyph) in PAGES {
        if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)) {
            v.push(ranked(st, q, format!("page:{url}"), hit(tr(name), tr("Windows settings"), IconRef::Glyph(*glyph), tr("Settings"), Act::Url(url.to_string()), s - 45)));
        }
    }
    for w in &st.wins {
        if q.chars().count() >= 3 {
            if let Some(s) = search::score(q, &w.title).filter(|s| *s > 100) {
                let id = st.owner.get(&w.hwnd).cloned().unwrap_or_default();
                v.push(hit(&w.title, &st.app_name(&id), IconRef::App(id), tr("Open window"), Act::Window(w.hwnd), s - 70));
            }
        }
    }
    if let Some(u) = search::as_url(q) {
        v.push(url_hit(q, u, 940));
    }
    v.push(web_search(st, query));
    sort(&mut v);
    v
}
pub fn sort(v: &mut [Hit]) {
    v.sort_by(|a, b| b.score.cmp(&a.score).then(a.title.len().cmp(&b.title.len())));
}
/// Recompute search results after the app list changed, keeping file hits that arrived earlier.
pub fn refresh(st: &State, query: &str, previous: &[Hit]) -> Vec<Hit> {
    let mut v = results(st, query);
    if !v.is_empty() {
        v.extend(previous.iter().filter(|h| matches!(h.icon, IconRef::File(_))).cloned());
        sort(&mut v);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        st.apps = ["Notepad", "Notion", "Steam", "Calculator"].iter().map(|n| smooth_platform::apps::App { id: n.to_lowercase(), name: n.to_string(), ..Default::default() }).collect();
        st
    }
    #[test]
    fn seeded_apps_and_sets_use_live_spelling_and_disappear_when_gone() {
        let mut st = state();
        st.apps[0].id = "Company.Notepad!App".into();
        st.cfg.sets.insert("Моя Работа".into(), Default::default());
        for (i, key) in ["cmd:Task Manager", "page:ms-settings:display", "app:company.notepad!app", "set:моя работа", "app:gone"].iter().enumerate() {
            st.search_history.record("abc", key, i as i64);
        }
        assert!(seed(&mut st));
        let hits = recents(&st);
        assert_eq!(hits.len(), 4);
        assert!(matches!(&hits[0].act, Act::RunSet(name) if name == "Моя Работа"));
        assert!(matches!(&hits[1].act, Act::Launch(id) if id == "Company.Notepad!App"));
        assert!(hits[1].more.iter().any(|m| matches!(&m.2, Act::Admin(id) if id == "Company.Notepad!App")));
        assert!(record(&mut st, &hits[1]));
        assert_eq!(recents(&st)[0].title, "Notepad");
        st.apps.remove(0);
        st.cfg.sets.clear();
        assert_eq!(recents(&st).len(), 2);
    }

    #[test]
    fn only_remember_explicit_choices_and_repeat_web_search_with_current_engine() {
        use smooth_core::config::Engine;
        let mut st = state();
        let id = st.notebook.add(1, 1);
        st.notebook.get_mut(id).unwrap().text = "secretword".into();
        for q in ["2+2", "timer 10", "secretword"] {
            let h = results(&st, q).remove(0);
            assert!(!record(&mut st, &h));
        }
        let q = "The Red Fox";
        st.cfg.search.engine = Engine::Google;
        let web = results(&st, q).into_iter().find(|h| h.kind == tr("Web")).unwrap();
        let app = results(&st, "notepad").remove(0);
        st.cfg.search.remember = false;
        assert!(!record(&mut st, &web));
        assert!(!record(&mut st, &app));
        assert!(st.search_history.is_empty());
        st.cfg.search.remember = true;
        assert!(record(&mut st, &web));
        assert!(st.search_history.targets.is_empty());
        assert_eq!(st.search_history.remembered_targets(), 1);
        st.cfg.search.engine = Engine::Bing;
        let h = recents(&st).remove(0);
        assert_eq!(h.title, q);
        assert!(matches!(h.act, Act::Url(url) if url == Engine::Bing.url(q)));
        st.cfg.search.remember = false;
        assert!(recents(&st).is_empty());
    }

    #[test]
    fn start_only_finds_settings_by_title() {
        let st = state();
        for q in ["no", "sh", "ша", "stopwatch"] {
            assert!(!results(&st, q).iter().any(|h| matches!(h.act, Act::FindSetting(..))));
        }
        assert!(crate::views::settings::matches(&st, "stopwatch").iter().any(|s| s.title == "Timer and focus"));
    }

    #[test]
    fn settings_follow_apps_and_take_at_most_two_rows() {
        let mut st = state();
        st.apps[0].name = "Shadow".into();
        let hits = results(&st, "shadow");
        let settings: Vec<_> = hits.iter().enumerate().filter(|(_, h)| matches!(h.act, Act::FindSetting(..))).collect();
        assert!((1..=2).contains(&settings.len()));
        assert!(hits.iter().position(|h| matches!(h.act, Act::Launch(_))).unwrap() < settings[0].0);
        assert!(matches!(settings[0].1.act, Act::FindSetting(Page::Colors, _)));
    }

    #[test]
    fn the_obvious_answer_comes_first() {
        let st = state();
        let first = |q: &str| results(&st, q)[0].title.clone();
        assert_eq!(first("notep"), "Notepad");
        assert_eq!(first("2+2*3"), "8");
        assert_eq!(first("timer 10"), "Timer 10m");
        assert_eq!(first("yt lofi beats"), "YouTube: lofi beats");
        assert_eq!(first("rust-lang.org"), "rust-lang.org");
        assert_eq!(first("shut"), "Shut down");
        assert_eq!(first("how tall is the eiffel tower"), "how tall is the eiffel tower");
        assert!(results(&st, "  ").is_empty());
    }
    #[test]
    fn pinning_from_the_results_can_be_taken_back() {
        let mut st = state();
        st.results = results(&st, "notep");
        let can = |st: &State, on: bool| st.results[0].more.iter().any(|m| matches!(&m.2, Act::StartPin(id, x) if id == "notepad" && *x == on));
        assert!(can(&st, true) && !can(&st, false));
        st.cfg.bar.start_pins = Some(vec!["notepad".into()]);
        pins_changed(&mut st);
        assert!(can(&st, false) && !can(&st, true));
        assert!(st.results.iter().filter(|h| !matches!(h.act, Act::Launch(_))).all(|h| h.more.is_empty()));
    }
    #[test]
    fn an_app_can_be_found_and_removed() {
        let mut st = state();
        let what = |st: &State, id: &str| with_app(st, id).concat().iter().map(|m| m.1).collect::<Vec<_>>();
        let (at, off) = ("Open file location", "Uninstall…");
        assert!(![at, off].iter().any(|t| what(&st, "notepad").contains(t)));
        (st.apps[0].target, st.apps[0].remove) = (r"C:\Notes\n.exe".into(), Remove::Entry(Default::default()));
        assert!([at, off].iter().all(|t| what(&st, "notepad").contains(t)));
        // Nothing goes without a question.
        assert!(with_app(&st, "notepad")[2].iter().all(|m| matches!(&m.2, Act::Open(What::Menu(Menu::Uninstall(id))) if id == "notepad")));
        (st.apps[1].id, st.apps[1].place) = ("Notion_x!App".into(), r"C:\Apps\Notion".into());
        assert!([at, "App settings"].iter().all(|t| what(&st, "Notion_x!App").contains(t)));
        assert!(what(&st, r"D:\tool.exe").contains(&at));
    }
    /// Reads the sources, so that no text of the interface is forgotten.
    #[test]
    fn everything_has_a_translation() {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for f in std::fs::read_dir(dir).unwrap().flatten() {
                if f.path().is_dir() {
                    walk(&f.path(), out);
                } else if f.path().extension().is_some_and(|e| e == "rs") {
                    let s = std::fs::read_to_string(f.path()).unwrap();
                    out.extend(s.split("tr(\"").skip(1).filter_map(|t| Some(t[..t.find("\")")?].to_string())));
                }
            }
        }
        let mut all: Vec<String> = PAGES.iter().map(|p| p.0.to_string()).collect();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        all.retain(|t| !t.contains("\").skip"));
        assert!(all.len() > 300);
        let missing: Vec<_> = all.iter().filter(|t| !smooth_core::i18n::known(t)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
    #[test]
    fn the_web_is_always_an_option() {
        assert!(results(&state(), "zzzz").iter().any(|h| matches!(&h.act, Act::Url(u) if u.contains("zzzz"))));
    }
    #[test]
    fn refresh_drops_uninstalled_apps_and_keeps_files() {
        let mut st = state();
        let mut prev = results(&st, "notep");
        prev.push(file_hit(&st, "notep", &smooth_platform::files::Hit { name: "notes.txt".into(), path: r"C:\notes.txt".into(), folder: false }));
        st.apps.retain(|a| a.id != "notepad");
        let after = refresh(&st, "notep", &prev);
        assert!(!after.iter().any(|h| matches!(&h.act, Act::Launch(id) if id == "notepad")));
        assert!(after.iter().any(|h| matches!(&h.icon, IconRef::File(p) if p == r"C:\notes.txt")));
    }

    #[test]
    fn chosen_search_results_rank_higher_and_respect_toggle_and_clear() {
        let mut st = state();
        st.apps.push(smooth_platform::apps::App { id: "vsc".into(), name: "Visual Studio Code".into(), ..Default::default() });
        st.apps.push(smooth_platform::apps::App { id: "cb".into(), name: "CodeBlocks".into(), ..Default::default() });

        // Before any picks, "CodeBlocks" starts with "code" so it ranks above "Visual Studio Code".
        assert_eq!(results(&st, "code")[0].title, "CodeBlocks");

        // User picks "Visual Studio Code" for "code".
        let picked = results(&st, "code").into_iter().find(|h| h.title == "Visual Studio Code").unwrap();
        st.search_history.record("code", picked.key.as_deref().unwrap(), st.now);
        assert_eq!(results(&st, "code")[0].title, "Visual Studio Code");

        // Turning off "remember" stops applying the boost without losing saved data.
        st.cfg.search.remember = false;
        assert_eq!(results(&st, "code")[0].title, "CodeBlocks");

        // Turning it back on restores the ranking; clearing resets it permanently.
        st.cfg.search.remember = true;
        assert_eq!(results(&st, "code")[0].title, "Visual Studio Code");
        st.search_history.clear();
        assert_eq!(results(&st, "code")[0].title, "CodeBlocks");
    }

    #[test]
    fn url_shortcut_and_trimmed_web_recent_entries_stay_accurate_and_unranked() {
        let mut st = state();

        // 5a: typed URL comes back as "Open in the browser" with the exact address, distinct from web:.
        let url_hits = results(&st, "rust-lang.org");
        let open_url = url_hits.iter().find(|h| h.sub == tr("Open in the browser")).unwrap().clone();
        let search_url = url_hits.iter().find(|h| h.sub.starts_with(tr("Search with"))).unwrap().clone();
        assert_eq!(open_url.key.as_deref(), Some("url:rust-lang.org"));
        assert_eq!(search_url.key.as_deref(), Some("web:rust-lang.org"));
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("rust-lang.org"));
        assert!(record(&mut st, &open_url));
        assert!(record(&mut st, &search_url));

        // 5a: shortcut "yt lofi beats" comes back as "YouTube: lofi beats", distinct from ordinary web:.
        let sc_hits = results(&st, "yt   lofi   beats");
        let yt = sc_hits.iter().find(|h| h.title == "YouTube: lofi beats").unwrap().clone();
        let plain = sc_hits.iter().find(|h| h.title == "yt lofi beats").unwrap().clone();
        assert_eq!(yt.key.as_deref(), Some("shortcut:yt lofi beats"));
        assert_eq!(plain.key.as_deref(), Some("web:yt lofi beats"));
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("yt   lofi   beats"));
        assert!(record(&mut st, &yt));
        assert!(record(&mut st, &plain));
        assert!(st.search_history.queries.is_empty() && st.search_history.targets.is_empty());

        let listed = recents(&st);
        let yt_back = listed.iter().find(|h| h.key.as_deref() == Some("shortcut:yt lofi beats")).unwrap();
        assert_eq!(yt_back.title, "YouTube: lofi beats");
        assert!(matches!((&yt_back.act, &yt.act), (Act::Url(a), Act::Url(b)) if a == b));
        let plain_back = listed.iter().find(|h| h.key.as_deref() == Some("web:yt lofi beats")).unwrap();
        assert_eq!(plain_back.title, "yt lofi beats");
        assert!(matches!((&plain_back.act, &plain.act), (Act::Url(a), Act::Url(b)) if a == b));
        let url_back = listed.iter().find(|h| h.key.as_deref() == Some("url:rust-lang.org")).unwrap();
        assert_eq!(url_back.sub, tr("Open in the browser"));
        assert!(matches!((&url_back.act, &open_url.act), (Act::Url(a), Act::Url(b)) if a == b));

        // 5b: web queries are trimmed and single-spaced, so "cat " and "cat" are one entry.
        st.search_history.clear();
        let cat_a = results(&st, "cat ").into_iter().find(|h| h.key.as_deref() == Some("web:cat")).unwrap();
        let cat_b = results(&st, "cat").into_iter().find(|h| h.key.as_deref() == Some("web:cat")).unwrap();
        assert!(record(&mut st, &cat_a));
        assert!(record(&mut st, &cat_b));
        let listed = recents(&st);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].key.as_deref(), Some("web:cat"));
        assert_eq!(listed[0].title, "cat");

        // All up to 30 stored recents are returned (no 8-row limit).
        for i in 0..30 {
            st.search_history.remember(&format!("web:q{i}"), false);
        }
        assert_eq!(recents(&st).len(), 30);
    }
}
