use super::{pipe::{Pipe, Sender}, wire::Frame, *};
use crate::{keys::{self, Key}, wins, Post};
use std::sync::{Arc, LazyLock, Mutex, atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}, mpsc};
use windows::Win32::UI::WindowsAndMessaging::*;

// The elevated side has no access to the shell's configuration or launch commands.
pub fn serve(version: u32, panel: &str) -> Result<()> {
    let path = file()?;
    if version != VERSION || !elevated() || !Path::new(panel).is_absolute()
        || !same(&std::env::current_exe()?.to_string_lossy(), &path.to_string_lossy())
        || !ordinary(path.parent().unwrap(), true) || !ordinary(&path, false) {
        return Err(E_ACCESSDENIED.into());
    }
    let pipe = Arc::new(Pipe::server(&pipe::name()?)?.accept(|pid| pipe::peer(pid, panel, true))?);
    let tx = pipe.writer();
    tx.send(Frame::Hello(VERSION));
    let out = tx.clone();
    let post: Post<Key> = Arc::new(move |k| out.send(Frame::Key(k, keys::generation())));
    let out = tx.clone();
    let shot: Post<()> = Arc::new(move |()| out.send(Frame::Snip));
    let (queue, requests) = mpsc::sync_channel(16);
    let out = tx.clone();
    util::thread("helper-front", move || {
        while let Ok((id, h)) = requests.recv() {
            let ok = unsafe {
                if let Some(h) = h {
                    wins::exists(h) && {
                        util::earn_foreground();
                        SetForegroundWindow(GetLastActivePopup(util::hwnd(h))).as_bool()
                    }
                } else {
                    util::earn_foreground();
                    AllowSetForegroundWindow(ASFW_ANY).is_ok()
                }
            };
            out.send(Frame::Fronted(id, ok));
        }
    });
    let result = loop {
        match pipe.read(INFINITE) {
            Ok(Frame::State(s)) => {
                keys::configure(s.win, s.alt_tab, s.volume, s.clips);
                keys::recording(s.recording);
                keys::set_hotkeys(s.hotkeys);
                let ok = if s.enabled { keys::install(post.clone(), Some(shot.clone())) } else { keys::uninstall() };
                if !ok { break Err(E_FAIL.into()); }
                tx.send(Frame::Ready);
            }
            Ok(Frame::SwitchEnd(g)) if g > 0 && g <= u64::MAX / 2 => keys::finish(g),
            Ok(Frame::Front(id, h)) if id != 0 => {
                if queue.try_send((id, Some(h))).is_err() { break Err(E_FAIL.into()); }
            }
            // Request zero acknowledges LetForward before the panel starts an app.
            Ok(Frame::LetForward) => if queue.try_send((0, None)).is_err() { break Err(E_FAIL.into()); },
            Err(_) => break Ok(()),
            _ => break Err(E_INVALIDARG.into())
        }
    };
    pipe.cancel();
    keys::uninstall();
    result
}

#[derive(Default)]
struct Route {
    local: Option<Post<Key>>,
    remote: Option<Sender>,
    sent: Option<State>,
    pending: usize,
    reply: Option<(u32, mpsc::Sender<bool>)>,
}

static ROUTE: LazyLock<Mutex<Route>> = LazyLock::new(Default::default);

#[derive(Debug, PartialEq)]
enum Owner { None, Panel, Worker }
fn owner(enabled: bool, connected: bool) -> Owner {
    if !enabled { Owner::None } else if connected { Owner::Worker } else { Owner::Panel }
}

impl Route {
    fn publish(&mut self) {
        if let Some(tx) = &self.remote {
            let state = keys::snapshot(self.local.is_some());
            if self.sent.as_ref() != Some(&state) {
                self.sent = Some(state.clone());
                self.pending += 1;
                tx.send(Frame::State(state));
            }
        }
    }

    /// False if the keys belong to the panel now and it could not take them.
    fn apply(&mut self) -> bool {
        self.publish();
        match owner(self.local.is_some(), self.remote.is_some()) {
            Owner::Panel => return keys::install(self.local.clone().unwrap(), None),
            Owner::None => {
                keys::uninstall();
                keys::finish(keys::generation());
            }
            Owner::Worker => {}
        }
        true
    }
}

pub(crate) fn route(post: Option<Post<Key>>) {
    let mut r = ROUTE.lock().unwrap();
    r.local = post;
    if !r.apply() { again(); }
}
/// A worker that hangs or is still leaving holds the lease. The keys must not stay without an owner.
fn again() {
    util::thread("keys-again", || {
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(250));
            if ROUTE.lock().unwrap().apply() { break; }
        }
    });
}
pub(crate) fn sync() { ROUTE.lock().unwrap().publish(); }
pub(crate) fn switch_end(g: u64) {
    if let Some(tx) = &ROUTE.lock().unwrap().remote { tx.send(Frame::SwitchEnd(g)); }
}

fn request(h: Option<isize>) -> bool {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let id = if h.is_some() { NEXT.fetch_add(1, Relaxed).max(1) } else { 0 };
    let (answer, rx) = mpsc::channel();
    {
        let mut r = ROUTE.lock().unwrap();
        let Some(tx) = &r.remote else { return false };
        if r.reply.is_some() || !wins::elevated(wins::pid(unsafe { GetForegroundWindow() })) { return false; }
        tx.send(h.map_or(Frame::LetForward, |h| Frame::Front(id, h)));
        r.reply = Some((id, answer));
    }
    let result = rx.recv_timeout(Duration::from_millis(150));
    if result.is_err() {
        let mut r = ROUTE.lock().unwrap();
        if r.reply.as_ref().is_some_and(|(n, _)| *n == id) { r.reply = None; }
    }
    result.unwrap_or(false)
}
pub(crate) fn front(h: isize) -> bool { request(Some(h)) }
pub(crate) fn forward() -> bool { request(None) }

pub fn disconnect() {
    if let Some(tx) = &ROUTE.lock().unwrap().remote { tx.cancel(); }
}

/// Called on a panel worker. Keep the local hook until Hello and an idle keyboard.
pub fn connect(cancel: &AtomicBool, ready: Post<()>, post: Post<(Key, u64)>) -> Result<()> {
    let name = pipe::name()?;
    let path = file()?;
    let until = Instant::now() + Duration::from_secs(10);
    let pipe = loop {
        if cancel.load(Relaxed) || Instant::now() >= until { return Err(E_ABORT.into()); }
        match Pipe::client(&name, |pid| pipe::peer(pid, &path.to_string_lossy(), false)) {
            Ok(p) => break Arc::new(p),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    let ms = until.saturating_duration_since(Instant::now()).as_millis().min(1000) as u32;
    if pipe.read(ms)? != Frame::Hello(VERSION) { return Err(E_FAIL.into()); }
    loop {
        let mut r = ROUTE.lock().unwrap();
        if cancel.load(Relaxed) || r.remote.is_some() || !pipe.alive() { return Err(E_ABORT.into()); }
        if keys::handoff() {
            r.remote = Some(pipe.writer());
            r.publish();
            break;
        }
        drop(r);
        std::thread::sleep(Duration::from_millis(10));
    }
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut live = false;
    let result = loop {
        let ms = if live { INFINITE } else { deadline.saturating_duration_since(Instant::now()).as_millis() as u32 };
        if ms == 0 || cancel.load(Relaxed) { break Err(E_ABORT.into()); }
        match pipe.read(ms) {
            Ok(Frame::Ready) => {
                let mut r = ROUTE.lock().unwrap();
                if r.pending == 0 { break Err(E_INVALIDARG.into()); }
                r.pending -= 1;
                drop(r);
                if !live { live = true; ready(()); }
            }
            Ok(Frame::Key(k, g)) if g <= u64::MAX / 2 => {
                if matches!(k, Key::Switch(_)) {
                    if g == 0 { break Err(E_INVALIDARG.into()); }
                    keys::mirror(g);
                }
                post((k, g));
            }
            Ok(Frame::Snip) => keys::snip(),
            Ok(Frame::Fronted(id, ok)) => {
                let mut r = ROUTE.lock().unwrap();
                if r.reply.as_ref().is_some_and(|(n, _)| *n == id) {
                    let (_, answer) = r.reply.take().unwrap();
                    let _ = answer.send(ok);
                }
            }
            _ => break Err(E_FAIL.into())
        }
    };
    pipe.cancel();
    drop(pipe);
    let mut r = ROUTE.lock().unwrap();
    r.remote = None;
    r.reply = None;
    r.pending = 0;
    r.sent = None;
    if keys::switching() {
        let g = keys::generation();
        keys::finish(g);
        post((Key::SwitchDone, g));
    }
    if !r.apply() { again(); }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_owner() {
        assert_eq!(owner(false, false), Owner::None);
        assert_eq!(owner(false, true), Owner::None);
        assert_eq!(owner(true, false), Owner::Panel);
        assert_eq!(owner(true, true), Owner::Worker);
    }
}
