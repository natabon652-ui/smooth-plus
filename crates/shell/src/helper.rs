//! Lifetime of the optional keyboard worker, independent of settings previews.
use crate::app::App;
use crate::jobs::{Link, Msg};
use crate::views::topic;
use smooth_core::i18n::tr;
use smooth_platform::{helper::{self, Asked, Rights}, util, wins};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status { Off, Waiting, Running, Failed }

pub enum Event { Explain, Denied(String), Connected(bool), Lost, Failed }

fn allowed(enabled: bool, rights: Rights, trial: bool, hands_off: bool, env: [bool; 3]) -> bool {
    enabled && rights == Rights::Plain && !trial && !hands_off && !env.into_iter().any(|v| v)
}

fn environment() -> [bool; 3] {
    ["SMOOTH_HOME", "SMOOTH_TEST", "SMOOTH_SCREEN"].map(|k| std::env::var_os(k).is_some())
}

/// So long the worker has to live before its end counts as the first one again.
const STEADY: Duration = Duration::from_secs(600);

pub fn uninstall(owner: isize) {
    if !cfg!(test) && !environment().contains(&true) && helper::exists() {
        if let Ok(user) = helper::sid() {
            let _ = helper::ask_raised(&format!("--helper-remove {user}"), owner);
        }
    }
}

#[derive(Default)]
pub struct Controller { cancel: Arc<AtomicBool> }
impl Controller {
    pub fn stop(&self) {
        self.cancel.store(true, Relaxed);
        helper::disconnect();
    }
}

impl App {
    pub fn start_helper(&mut self) {
        if allowed(self.st.cfg.general.helper, self.st.rights, self.run.trial, self.run.hands_off, environment()) {
            self.helper_job(true);
        }
    }

    pub fn toggle_helper(&mut self, on: bool) {
        if self.st.cfg.general.helper == on || !allowed(true, self.st.rights, self.run.trial, self.run.hands_off, environment()) { return; }
        self.controller.stop();
        self.set(|c| c.general.helper = on);
        self.save();
        self.helper_job(on);
    }

    fn helper_job(&mut self, on: bool) {
        if cfg!(test) { return; }
        self.controller.cancel = Arc::new(AtomicBool::new(false));
        self.st.helper = if on { Status::Waiting } else { Status::Off };
        self.dirty |= topic::VIEW;
        let cancel = self.controller.cancel.clone();
        let link = self.link.clone();
        // Windows shows its question above the window that asks.
        let owner = self.screens.first().map_or(0, |s| s.input);
        util::thread("keyboard-helper", move || job(on, owner, cancel, link));
    }

    pub fn helper_event(&mut self, cancel: Arc<AtomicBool>, event: Event) {
        if cancel.load(Relaxed) || !Arc::ptr_eq(&cancel, &self.controller.cancel) { return; }
        self.st.gentle = true;
        self.dirty |= topic::VIEW;
        match event {
            Event::Explain => self.say(tr("Smooth Plus asks for administrator rights"), tr("For its small helper, so that Win works in games run as administrator. You can say no.")),
            Event::Denied(reason) => {
                self.st.helper = Status::Off;
                self.set(|c| c.general.helper = false);
                self.save();
                let message = tr("Windows did not give permission. The bar works as before.");
                if reason.is_empty() { self.say(smooth_core::NAME, message); }
                else { self.say(message, &reason); }
            }
            Event::Connected(installed) => {
                self.st.helper = Status::Running;
                if installed { self.say(smooth_core::NAME, tr("Keys now work in such games too")); }
            }
            Event::Lost => self.st.helper = Status::Waiting,
            Event::Failed => self.st.helper = Status::Failed,
        }
    }
}

fn job(on: bool, owner: isize, cancel: Arc<AtomicBool>, link: Link) {
    static REQUEST: Mutex<()> = Mutex::new(());
    let tell = |e| link.send(Msg::Helper(cancel.clone(), e));
    let wait = |ms| {
        let until = Instant::now() + Duration::from_millis(ms);
        while !cancel.load(Relaxed) {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() { return true; }
            std::thread::sleep(left.min(Duration::from_millis(100)));
        }
        false
    };
    let mut installed = false;
    {
        let _request = REQUEST.lock().unwrap();
        if cancel.load(Relaxed) { return; }
        if !on { return uninstall(owner); }
        let Ok(exe) = std::env::current_exe() else { return tell(Event::Failed) };
        let Some(panel) = exe.to_str() else { return tell(Event::Failed) };
        if !helper::ready(panel) {
            if !wait(3000) { return; }
            // Nobody wants a question in the middle of a game or a film.
            while wins::fullscreen(wins::foreground()).is_some() || wins::game_running() {
                if !wait(5000) { return; }
            }
            tell(Event::Explain);
            if !wait(1500) { return; }
            let user = match helper::sid() {
                Ok(s) => s,
                Err(e) => return tell(Event::Denied(e.to_string())),
            };
            match helper::ask_raised(&format!("--helper-setup {user} \"{panel}\""), owner) {
                Asked::Done => installed = true,
                Asked::Refused => return tell(Event::Denied(String::new())),
                Asked::Failed(e) => return tell(Event::Denied(e)),
            }
        }
    }
    const AGAIN: [u64; 4] = [0, 5000, 30000, 120000];
    let mut turn = 0;
    while let Some(delay) = AGAIN.get(turn) {
        if !wait(*delay) { return; }
        turn += 1;
        if helper::run(turn % 2 == 0).is_ok() {
            let since = Instant::now();
            let ready = Arc::new(AtomicBool::new(false));
            let (flag, token, to) = (ready.clone(), cancel.clone(), link.clone());
            let _ = helper::connect(&cancel, Arc::new(move |()| {
                flag.store(true, Relaxed);
                to.send(Msg::Helper(token.clone(), Event::Connected(installed)));
            }), link.post(Msg::RemoteKey));
            if ready.load(Relaxed) {
                installed = false;
                if since.elapsed() > STEADY { turn = 1; }
                tell(Event::Lost);
            }
        }
    }
    tell(Event::Failed);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_policy() {
        for rights in [Rights::Whole, Rights::Raised, Rights::Plain] {
            for bits in 0..64 {
                let b = |i: u32| bits & (1i32 << i) != 0;
                assert_eq!(allowed(b(0), rights, b(1), b(2), [b(3), b(4), b(5)]), bits == 1 && rights == Rights::Plain);
            }
        }
    }
}
