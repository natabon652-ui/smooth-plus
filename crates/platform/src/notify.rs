//! Notifications that other apps show.
use crate::sqlite::Db;
use crate::Post;
use smooth_core::toast::{face, launch, lines, link, reply, Face, Reply};
use std::collections::{HashMap, HashSet};
use std::ffi::CStr;
use std::path::Path;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::core::*;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;
use windows::Win32::System::Com::{CoAllowSetForegroundWindow, CoCreateInstance, CoInitializeEx, CoUninitialize, IIDFromString, CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::Notifications::{INotificationActivationCallback, NOTIFICATION_USER_INPUT_DATA};

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    /// What Windows starts when it is clicked, if the program wrote that down.
    pub program: String,
    pub title: String,
    pub body: String,
    /// Seconds since 1970, UTC.
    pub at: i64,
    pub face: Option<Face>,
    /// Where a click leads, when the notification says so itself.
    pub link: Option<String>,
    /// Only present when the sender also registered a COM activator.
    pub reply: Option<Reply>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Windows does not let us read them.
    Denied,
    /// Everything there is, and which of it is new.
    All(Vec<Note>, Vec<u32>),
    Replied(u32, bool),
    /// Whether the program that sent it has been told it was clicked.
    Opened(Box<Note>, bool),
}
#[derive(Clone)]
pub enum Cmd {
    Look,
    Remove(u32),
    Clear,
    /// Include the original target along with the id, in case Windows reused it.
    Reply(Box<Note>, String),
    /// It was clicked: the program may know better what to show than its window.
    Open(Box<Note>),
}

type Activators = HashMap<String, Option<GUID>>;

fn class(value: &str) -> Option<GUID> {
    let s = value.trim();
    let s = s.strip_prefix('{').and_then(|s| s.strip_suffix('}')).unwrap_or(s);
    if s.len() != 36 || s.contains('\0') {
        return None;
    }
    unsafe { IIDFromString(&HSTRING::from(format!("{{{s}}}"))).ok() }.filter(|g| *g != GUID::zeroed())
}

fn packaged(id: &str, app: &str) -> Option<GUID> {
    use windows::ApplicationModel::AppInfo;
    use windows::Data::Xml::Dom::XmlDocument;
    if app.is_empty() || !app.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) {
        return None;
    }
    let info = AppInfo::GetFromAppUserModelId(&HSTRING::from(id)).ok()?;
    let path = info.Package().ok()?.InstalledPath().ok()?.to_string();
    let xml = std::fs::read_to_string(Path::new(&path).join("AppxManifest.xml")).ok()?;
    let doc = XmlDocument::new().ok()?;
    doc.LoadXml(&HSTRING::from(xml.trim_start_matches('\u{feff}'))).ok()?;
    // A package can contain several apps, each with a different activator.
    let query = format!("//*[local-name()='Application' and @Id='{app}']/*[local-name()='Extensions']/*[local-name()='Extension' and @Category='windows.toastNotificationActivation']/*[local-name()='ToastNotificationActivation']/@ToastActivatorCLSID");
    let node = doc.SelectSingleNode(&HSTRING::from(query)).ok()?;
    class(&node.InnerText().ok()?.to_string())
}

fn activator(id: &str) -> Option<GUID> {
    if id.is_empty() || id.contains(['\\', '/', ':', '\0']) {
        return None;
    }
    if let Some((_, app)) = id.split_once('!') {
        return packaged(id, app);
    }
    let key = format!(r"Software\Classes\AppUserModelId\{id}");
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if let Some(value) = crate::util::reg_text(root, &key, "CustomActivator") {
            return class(&value);
        }
    }
    crate::apps::shortcut_activator(id)
}

/// Own all four terminated strings for the duration of Activate. The typed text
/// goes only in the single user input value, never in the action arguments.
fn arguments(id: &str, action: &Reply, text: &str) -> Option<[HSTRING; 4]> {
    let parts = [id, &action.arguments, &action.input, text];
    parts.iter().all(|s| !s.trim().is_empty() && !s.contains('\0')).then(|| parts.map(HSTRING::from))
}

fn dispatch(id: u32, clsid: GUID, parts: [HSTRING; 4], post: Post<Event>) {
    // A slow local server must not hold up the listener or the UI.
    let done = post.clone();
    let worker = std::thread::Builder::new().name("toast-reply".into()).spawn(move || {
        let [app, args, key, value] = parts;
        let ok = unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                let data = [NOTIFICATION_USER_INPUT_DATA { Key: PCWSTR(key.as_ptr()), Value: PCWSTR(value.as_ptr()) }];
                let result = CoCreateInstance::<_, INotificationActivationCallback>(&clsid, None, CLSCTX_LOCAL_SERVER)
                    .and_then(|callback| callback.Activate(&app, &args, &data));
                CoUninitialize();
                result.is_ok()
            } else {
                false
            }
        };
        done(Event::Replied(id, ok));
    });
    if worker.is_err() {
        post(Event::Replied(id, false));
    }
}

/// Tell the program that its notification was clicked, the way Windows does it.
fn click(note: Box<Note>, clsid: GUID, args: String, post: Post<Event>) {
    let (done, back) = (post.clone(), note.clone());
    let worker = std::thread::Builder::new().name("toast-click".into()).spawn(move || {
        let (app, args) = (HSTRING::from(note.aumid.as_str()), HSTRING::from(args));
        let ok = unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                let result = CoCreateInstance::<_, INotificationActivationCallback>(&clsid, None, CLSCTX_LOCAL_SERVER).and_then(|callback| {
                    // Otherwise its window would only blink on the taskbar.
                    let _ = CoAllowSetForegroundWindow(&callback, None);
                    callback.Activate(&app, &args, &[])
                });
                CoUninitialize();
                result.is_ok()
            } else {
                false
            }
        };
        if ok {
            // Its window needs a moment to come forward.
            std::thread::sleep(Duration::from_millis(700));
        }
        done(Event::Opened(note, ok));
    });
    if worker.is_err() {
        post(Event::Opened(back, false));
    }
}

const ONE: &CStr = c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Id = ?1 ORDER BY n.ArrivalTime DESC LIMIT 1";
fn list() -> Option<Db> {
    let dir = std::env::var_os("LOCALAPPDATA")?;
    Db::open(&Path::new(&dir).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))
}
/// The original text of one of them.
fn words(id: u32) -> Option<String> {
    list()?.rows(ONE, id as i64)?.pop()?.into_iter().next()
}

/// Read them from the list that Windows itself keeps. The official way to the words of a notification brings
/// some builds of Windows 11 down, along with whoever asked, as soon as there are three of them. It also leaves
/// out the pictures. `None` when the list cannot be read or looks different than expected. `known` are those
/// from the last time.
fn read(ids: &[u32], known: &[Note], cache: &mut Activators) -> Option<Vec<Note>> {
    let db = list()?;
    let mut out = vec![];
    for id in ids {
        let Some([xml, sender, at]) = db.rows(ONE, *id as i64)?.pop().and_then(|r| <[String; 3]>::try_from(r).ok()) else { continue };
        let reply = reply(&xml).filter(|_| cache.entry(sender.clone()).or_insert_with(|| activator(&sender)).is_some());
        let mut lines = lines(&xml);
        let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
        out.push(Note {
            id: *id,
            app: known.iter().find(|n| n.aumid == sender).map_or_else(|| crate::apps::sender_name(&sender), |n| n.app.clone()),
            program: known.iter().find(|n| n.aumid == sender).map_or_else(|| crate::apps::sender_program(&sender), |n| n.program.clone()),
            aumid: sender,
            title,
            body: lines.join("\n"),
            at: at.parse::<i64>().unwrap_or(0) / 10_000_000 - 11_644_473_600,
            face: face(&xml),
            link: link(&xml),
            reply,
        });
    }
    Some(out)
}
/// The official way, in case the other one stops working.
fn ask(n: &UserNotification) -> Result<Note> {
    // Windows does not say who sent it when the program was not installed as a package.
    let info = n.AppInfo().ok();
    let mut lines = vec![];
    for b in n.Notification()?.Visual()?.Bindings()? {
        for t in b.GetTextElements()? {
            let t = t.Text()?.to_string();
            if !t.trim().is_empty() {
                lines.push(t.trim().to_string());
            }
        }
    }
    let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
    let aumid = info.as_ref().and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default();
    Ok(Note {
        id: n.Id()?,
        app: info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default(),
        program: if aumid.is_empty() { String::new() } else { crate::apps::sender_program(&aumid) },
        aumid,
        title,
        body: lines.join("\n"),
        at: n.CreationTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
        face: None,
        link: None,
        reply: None,
    })
}

pub fn start(post: Post<Event>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("notifications", move || {
        let Ok(l) = UserNotificationListener::Current() else { return post(Event::Denied) };
        let allowed = |s: Result<UserNotificationListenerAccessStatus>| s.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
        if !allowed(l.GetAccessStatus()) && !allowed(l.RequestAccessAsync().and_then(|a| a.join())) {
            post(Event::Denied);
        }
        let mut last: Vec<Note> = vec![];
        let mut cache = Activators::new();
        // What there was at the last look, words or not.
        let (mut looked, mut late): (Vec<u32>, u32) = (vec![], 0);
        let mut dismissed = HashSet::new();
        let mut seen: Option<HashSet<u32>> = None;
        loop {
            // The change event only works for packaged apps, so look every now and then.
            // One look costs well under a millisecond when nothing changed.
            match rx.recv_timeout(Duration::from_millis(1500)) {
                Ok(Cmd::Reply(note, text)) => {
                    let id = note.id;
                    let mut target = || -> Option<_> {
                        if cfg!(test) || dismissed.contains(&id) || !last.contains(&note) || !allowed(l.GetAccessStatus()) {
                            return None;
                        }
                        let fresh = read(&[id], &last, &mut cache)?.pop()?;
                        if fresh != *note {
                            return None;
                        }
                        Some((cache.get(&note.aumid).copied().flatten()?, arguments(&note.aumid, note.reply.as_ref()?, &text)?))
                    };
                    match target() {
                        Some((clsid, parts)) => dispatch(id, clsid, parts, post.clone()),
                        None => post(Event::Replied(id, false)),
                    }
                }
                Ok(Cmd::Open(note)) => {
                    let mut target = || -> Option<_> {
                        if cfg!(test) || !last.contains(&note) || !allowed(l.GetAccessStatus()) {
                            return None;
                        }
                        // Windows may have given the number to another one since.
                        if read(&[note.id], &last, &mut cache)?.pop()? != *note {
                            return None;
                        }
                        let args = launch(&words(note.id)?)?;
                        Some((cache.entry(note.aumid.clone()).or_insert_with(|| activator(&note.aumid)).as_ref().copied()?, args))
                    };
                    match target() {
                        Some((clsid, args)) => click(note, clsid, args, post.clone()),
                        None => post(Event::Opened(note, false)),
                    }
                }
                Ok(Cmd::Remove(id)) => {
                    dismissed.insert(id);
                    let _ = l.RemoveNotification(id);
                }
                Ok(Cmd::Clear) => {
                    dismissed.extend(last.iter().map(|n| n.id));
                    dismissed.extend(looked.iter().copied());
                    let _ = l.ClearNotifications();
                }
                Ok(Cmd::Look) | Err(RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
            if !allowed(l.GetAccessStatus()) {
                continue;
            }
            let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else { continue };
            let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
            dismissed.retain(|id| ids.contains(id));
            let ids: Vec<_> = ids.into_iter().filter(|id| !dismissed.contains(id)).collect();
            if seen.is_some() && ids.len() == looked.len() && ids.iter().all(|i| looked.contains(i)) {
                continue;
            }
            let mut now = match read(&ids, &last, &mut cache) {
                Some(v) => v,
                None if late < 5 => {
                    late += 1;
                    continue;
                }
                None => list.into_iter().filter_map(|n| ask(&n).ok()).collect(),
            };
            // One that is not written down yet is there the next time. If it never is, that is that.
            late = if now.len() < ids.len() && late < 5 { late + 1 } else { 0 };
            looked = if late == 0 { ids } else { vec![] };
            now.retain(|n| !dismissed.contains(&n.id) && (!n.title.is_empty() || !n.body.is_empty()));
            now.sort_by_key(|n| std::cmp::Reverse(n.at));
            let ids: HashSet<u32> = now.iter().map(|n| n.id).collect();
            // What was there before we started is not news.
            let new = seen.as_ref().map_or(vec![], |s| ids.difference(s).copied().collect());
            seen = Some(ids);
            if now != last {
                last = now.clone();
                post(Event::All(now, new));
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_arguments_keep_text_separate_and_reject_truncation() {
        let action = Reply { arguments: "reply=7&thread=2".into(), input: "answer".into(), placeholder: String::new() };
        let data = arguments("Test!App", &action, "Привет & 🙂").unwrap();
        assert_eq!(data.map(|s| s.to_string()), ["Test!App", "reply=7&thread=2", "answer", "Привет & 🙂"]);
        assert!(arguments("Test!App", &action, "a\0b").is_none());
        assert!(arguments("Test!App", &action, "  ").is_none());
    }
}
