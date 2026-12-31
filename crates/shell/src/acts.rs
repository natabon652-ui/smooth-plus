//! Doing what was asked for.
use crate::app::{App, Tick};
use crate::jobs;
use crate::overlay::{panel_owner, Slot};
use crate::state::*;
use crate::surface::{Poke, STEP};
use crate::views::topic;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::stash::StashKind;
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::{quickadd, Rect};
use smooth_platform::{apps, audio, clipboard, media, net, notify, taskbar, tray, util, wallpaper, wins};
use std::time::{Duration, Instant};

/// Where an action was started.
#[derive(Clone, Copy)]
pub struct At {
    pub monitor: isize,
    pub slot: Slot,
    pub from: Rect,
    pub x: f32,
    pub y: f32,
}

impl App {
    pub fn open_result(&mut self, i: usize, ctrl: bool, at: At) {
        if self.st.showing_recents() && (i >= self.st.results.len() || !self.st.cfg.search.remember || self.run.hands_off) {
            return;
        }
        let Some(h) = self.st.results.get(i).cloned() else { return };
        self.record_search_pick(&h);
        let admin = h.more.iter().find(|m| ctrl && matches!(m.2, Act::Admin(_))).map(|m| m.2.clone());
        self.act(admin.unwrap_or(h.act), at);
    }

    pub fn act(&mut self, a: Act, at: At) {
        if at.slot == Slot::Desk { self.finish_colour_drag(); }
        if !matches!(a, Act::None | Act::Slide(_)) {
            self.acted = Some(Instant::now());
        }
        // Confirmation menus for deleting a theme or set belong to the settings desk.
        let desk_menu = at.slot == Slot::Menu
            && matches!(self.shown.menu.as_ref().map(|p| &p.what), Some(What::Menu(Menu::Theme(_) | Menu::Set(_))));
        // A menu is gone once something was chosen from it.
        if at.slot == Slot::Menu {
            self.close_menu();
        }
        if at.slot == Slot::Desk && self.st.language_choices {
            self.st.language_choices = false;
            self.st.gentle = true;
            self.dirty |= topic::VIEW;
        }
        match a {
            Act::None | Act::Slide(_) => {}
            Act::FindSetting(page, row) => {
                self.open(What::Settings(page), Some(at.monitor), None);
                self.st.settings_from = None;
                self.st.find.target.set(Some((page, row)));
                self.st.gentle = true;
            }
            Act::LanguageChoices => {
                self.st.language_choices = true;
                self.st.gentle = true;
                self.dirty |= topic::VIEW;
            }
            Act::FoldSetting(page, key) => {
                self.st.settings_view.toggle(page, key);
                let open = self.st.settings_view.expanded(page, key);
                self.st.settings_view.reveal_fold.set(open.then_some((page, key)));
                self.st.gentle = true;
                self.dirty |= topic::VIEW;
            }
            Act::SettingsNav(from) => {
                self.st.settings_from = Some(from);
                self.st.gentle = true;
                self.dirty |= topic::VIEW;
            }
            Act::Open(What::Menu(m)) => {
                // A menu of the bar has nothing to do with the panel that is open next to it.
                if matches!(at.slot, Slot::Bar(i) if self.shown.panel.as_ref().is_some_and(|p| p.grows != Some(i))) {
                    self.close(false);
                }
                self.open_menu(What::Menu(m), at.monitor, at.from)
            }
            // It must not take the keyboard from whatever the screenshot is for.
            Act::Open(What::Shot) => self.open_soft(What::Shot, at.monitor, at.from),
            Act::Open(w) => {
                let from = matches!(w, What::Windows(_)).then_some(at.from);
                self.open(w, Some(at.monitor), from)
            }
            Act::Toggle(w) => {
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true)
                } else {
                    let from = (self.st.cfg.bar.floating_panels && panel_owner(&self.st, &w).is_some() || matches!(w, What::Widget(smooth_core::config::Island::Apps))).then_some(at.from);
                    self.open(w, Some(at.monitor), from)
                }
            }
            Act::Close if at.slot == Slot::Desk => self.leave_desk(),
            Act::MinimizeSettings => {
                self.shown.tip = None;
                self.dirty |= topic::VIEW;
                if let Some(screen) = self.screen(at.monitor) {
                    crate::win::minimize(screen.settings_hwnd);
                }
            }
            Act::Close => self.close(true),

            Act::App(id) => self.app(&id, at.monitor),
            Act::Windows(id) => self.open(What::Windows(id), Some(at.monitor), Some(at.from)),
            Act::Launch(id) => self.launch(id, false),
            Act::SearchBack => {
                self.opens(&at, false);
                self.leave_recents();
            }
            Act::ForgetSearch(key) => self.forget_search(Some(&key)),
            Act::ClearRecentSearches => self.forget_search(None),
            Act::Letters(on) => {
                self.leave_recents();
                self.opens(&at, on);
                self.st.letters = on;
                self.dirty |= topic::VIEW;
            }
            Act::Letter(letter) => {
                self.opens(&at, true);
                self.st.jump.set(Some(crate::views::start::letter_at(&self.st, letter)));
                self.st.letters = false;
                self.dirty |= topic::VIEW;
            }
            Act::Folder(name) => {
                self.leave_recents();
                self.st.pin_land.set(None);
                self.st.pin_out.set(None);
                if self.st.renaming_folder.is_some() {
                    self.commit_or_cancel_folder_rename();
                }
                self.st.closing_folder.set(if name.is_none() { self.st.folder.clone() } else { None });
                self.opens(&at, name.is_some());
                self.st.folder = name;
                self.dirty |= topic::VIEW;
            }
            Act::Admin(id) => self.launch(id, true),
            Act::NewWindow(id) => self.launch(id, false),
            Act::Pin(id) => {
                let mut v = self.st.pins().to_vec();
                if !v.contains(&id) {
                    v.push(id);
                }
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::Unpin(id) => {
                let mut v = self.st.pins().to_vec();
                v.retain(|p| *p != id);
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::StartPin(id, on) => {
                use crate::views::start;
                let saved = start::saved_pinned(&self.st);
                if start::is_pinned_in(&saved, &id) == on {
                    return;
                }
                self.st.pin_out.set(None);
                self.st.pin_appear.set((on && !self.motion.reduced && self.panel() == Some(&What::Start)
                    && self.st.folder.is_none() && !self.st.letters).then(|| id.clone()));
                let mut v = start::without(saved, &id);
                if on {
                    v.push(id);
                }
                self.set(|c| c.bar.start_pins = Some(v));
            }
            Act::ToFolder(id, name) => {
                let v = crate::views::start::put(crate::views::start::pinned(&self.st), &id, &name);
                self.set(|c| c.bar.start_pins = Some(v));
            }
            // From the menu the folder stays open, for the next one to be taken out.
            Act::FromFolder(id) => {
                use crate::views::start;
                let v = start::take_out(start::saved_pinned(&self.st), &id);
                self.set(|c| c.bar.start_pins = Some(v));
            }
            Act::RenameFolder(name) => self.start_folder_rename(name),
            Act::UngroupFolder(name) => {
                use crate::views::start;
                let animate = !self.motion.reduced && self.panel() == Some(&What::Start)
                    && self.st.folder.is_none() && !self.st.letters && self.st.draft(Field::Search).trim().is_empty();
                if self.st.renaming_folder.as_deref() == Some(name.as_str()) {
                    self.cancel_folder_rename();
                }
                if self.st.folder.as_deref() == Some(name.as_str()) {
                    self.st.closing_folder.set(None);
                    self.st.folder = None;
                }
                let saved = start::saved_pinned(&self.st);
                let v = start::ungroup_folder(saved.clone(), &name);
                if v != saved {
                    if animate {
                        let mut pending = self.st.ungrouping.take();
                        pending.extend(saved.into_iter().find(|p| start::folder(p).is_some_and(|f| f.0 == name)));
                        self.st.ungrouping.set(pending);
                    }
                    self.set(|c| c.bar.start_pins = Some(v));
                }
            }
            Act::Uninstall(id) => {
                self.expect();
                self.close(false);
                if let Some(a) = self.st.app(&id).cloned() {
                    if matches!(a.remove, Remove::Package(_)) {
                        self.say(&tr("Uninstalling {}").replace("{}", &a.name), "");
                    }
                    jobs::uninstall(&self.link, a);
                }
            }
            Act::HideApp(id) => self.set(|c| c.bar.hidden_apps.push(id)),
            Act::ChooseIcon(id) => {
                self.close(false);
                jobs::choose_icon(&self.link, id);
            }
            Act::ResetIcon(id) => self.set(|c| {
                c.bar.icons.remove(&id);
            }),
            Act::CloseApp(id) => {
                for h in self.windows_of(&id, at.monitor) {
                    wins::close(h);
                }
            }
            Act::EndTask(id) => {
                let mut pids: Vec<u32> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd) == Some(&id)).map(|w| w.pid).collect();
                pids.sort_unstable();
                pids.dedup();
                let failed = pids.into_iter().filter(|p| !wins::end_task(*p)).count();
                if failed > 0 {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&id));
                }
            }
            Act::EndProcess(pid) => {
                if !wins::end_task(pid) {
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::EndProgram(exe) => {
                let failed = smooth_platform::stats::pids_of(&exe).into_iter().filter(|p| !wins::end_task(*p)).count();
                if failed > 0 {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&exe));
                }
            }
            Act::Window(h) => {
                self.close(false);
                wins::activate(h);
            }
            Act::CloseWindow(h) => {
                self.stop_peek();
                wins::close(h);
                if self.panel() == Some(&What::Switcher) {
                    self.drop_from_switcher(h);
                }
                self.after(Tick::Windows, 200);
            }

            Act::ShowPlayer => {
                if let Some((app, title)) = self.st.shown_track().map(|t| (t.app.clone(), t.title.trim().to_lowercase())) {
                    if let Some(id) = self.st.player_app(&app) {
                        let playing = self.st.wins.iter().find(|w| self.st.owner.get(&w.hwnd) == Some(&id)
                            && !title.is_empty() && w.title.to_lowercase().contains(&title)).map(|w| w.hwnd);
                        if let Some(h) = playing {
                            self.close(false);
                            self.poke(&id, Poke::Hop(STEP));
                            wins::activate(h);
                        } else {
                            self.show(&id);
                        }
                    } else {
                        self.say(tr("Player not found"), "");
                    }
                }
            }
            Act::Media(c) => {
                if c == media::Cmd::Toggle {
                    if let Some(t) = &mut self.st.track {
                        // Do not wait for the player to answer.
                        (t.position, t.at, t.playing) = (t.now(), Instant::now(), !t.playing);
                        self.dirty |= topic::MEDIA;
                    } else if let Some(id) = self.st.last_track.as_ref().and_then(|t| self.st.player_app(&t.app)) {
                        self.show(&id);
                        return;
                    }
                }
                let _ = self.to.media.send(c);
            }
            Act::Timer(s) => self.timer(s, false),
            Act::Focus => self.timer(self.st.cfg.home.focus_minutes * 60, true),
            Act::NextLanguage => self.next_language(),
            Act::ShowDesktop => self.show_desktop(),
            Act::DiscordToggle(button) => {
                if !self.run.hands_off && !self.run.trial && tray::running() {
                    self.st.discord.toggle(&self.link, button);
                    self.dirty |= topic::DISCORD;
                }
            }
            Act::DiscordOpen => {
                if let Some((pid, kind)) = self.st.discord.target().filter(|_| !self.run.hands_off) {
                    if let Some(h) = crate::discord::windows(pid, kind).first() {
                        self.close(false);
                        // Like an icon on the bar: a second click puts it away.
                        if *h == self.st.active && !self.st.wins.iter().any(|w| w.hwnd == *h && w.minimized) {
                            wins::minimize(*h);
                        } else {
                            wins::activate(*h);
                        }
                    } else if let Some(i) = self.st.tray.iter().position(|i| i.discord.is_some_and(|d| d.0 == pid && (d.2 == kind || self.st.discord.is_zed(pid)))) {
                        self.tray_icon(i, at, tray::Click::Left);
                    }
                }
            }
            Act::TimerPause => {
                if let Some(t) = &mut self.st.timer {
                    match t.paused.take() {
                        Some(left) => t.ends = Instant::now() + left,
                        None => t.paused = Some(t.left()),
                    }
                }
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }
            Act::TimerStop => {
                self.st.timer = None;
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }
            Act::ClockTool(tool) => {
                self.set_field(None);
                self.st.clock_tool = tool;
                self.st.gentle = true;
                self.dirty |= topic::TIMER | topic::VIEW;
            }
            Act::StopwatchToggle => {
                self.st.stopwatch.toggle();
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER | topic::PILL;
            }
            Act::StopwatchReset => {
                self.st.stopwatch.reset();
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER | topic::PILL;
            }
            Act::AlarmMore => {
                self.st.alarm_from += crate::views::home::ALARMS;
                self.st.gentle = true;
                self.dirty |= topic::TIMER | topic::VIEW;
            }
            Act::AlarmToggle(id) => {
                self.st.ring_next.retain(|r| r.id != id);
                if self.st.alarms.toggle(id) {
                    self.st.gentle = true;
                    self.alarms_changed();
                }
            }
            Act::AlarmDelete(id) => {
                self.st.ring_next.retain(|r| r.id != id);
                if self.st.ringing.as_ref().is_some_and(|r| r.id == id) {
                    self.st.ringing = None;
                }
                if self.st.alarms.remove(id) {
                    self.st.gentle = true;
                    self.alarms_changed();
                }
            }
            Act::AlarmDismiss => self.dismiss_alarm(),
            Act::AlarmSnooze => self.snooze_alarm(),

            Act::Tab(t) => {
                if t != Tab::Notes {
                    self.cancel_reply_quiet();
                }
                self.set_field(None);
                self.st.tab = t;
                if self.viewing_notes() {
                    self.mark_notes_seen();
                }
                self.dirty |= topic::VIEW;
            }
            Act::Paste(id) => self.paste(id),
            Act::PasteEmoji(i) => self.paste_emoji(i),
            Act::CopyEmoji(i) => self.copy_emoji(i),
            Act::StashCopy(id) => self.copy_item(id),
            Act::StashCopyText(id) => self.copy_text_from_image(id),
            Act::StashQr(id) => self.toggle_qr(id, at.monitor),
            Act::Sort(s) => self.sort_clips(s),
            Act::Edit(p) => self.draw_on(p),
            Act::StashPin(id) => {
                if let Some(i) = self.st.stash.items.iter_mut().find(|i| i.id == id) {
                    i.pinned ^= true;
                }
                self.forget_pictures(vec![]);
            }
            Act::StashDelete(id) => {
                let gone = self.st.stash.remove(id);
                self.forget_pictures(gone);
            }
            Act::StashClear => {
                let gone = self.st.stash.clear();
                self.forget_pictures(gone);
            }
            Act::ShotDismiss => self.dismiss_shot(),
            Act::TodoDone(i) => {
                if let Some(t) = self.st.todos.get_mut(i) {
                    t.done ^= true;
                }
                self.todos_changed();
            }
            Act::TodoDelete(i) => {
                if i < self.st.todos.len() {
                    self.st.todos.remove(i);
                }
                self.todos_changed();
            }
            Act::Agent(id) => {
                if self.st.toast.as_ref().is_some_and(|t| t.to == To::Thread(id.clone())) {
                    self.st.toast = None;
                    self.dirty |= topic::NOTES;
                }
                if let Some(link) = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::link(&r, &id)) {
                    self.act(Act::Url(link), at);
                }
            }
            Act::Reply(id) => {
                let Some(n) = self.st.notes.iter().find(|n| n.id == id && self.st.can_reply(n)).cloned() else { return };
                // A home panel can occupy the same surface slot as an island.
                let island = self.screen(at.monitor).and_then(|s| s.surface(at.slot)).is_some_and(|s| matches!(s.what, What::Island(_)));
                if island && !self.st.toast.as_ref().is_some_and(|t| t.note == n) {
                    return;
                }
                self.start_reply(n, island, at.monitor, at.from);
            }
            Act::CancelReply => self.cancel_reply(),
            Act::NoteOpen(id) => {
                let note = self.st.notes.iter().find(|n| n.id == id).or(self.st.toast.as_ref().map(|t| &t.note)).cloned();
                match note {
                    Some(notify::Note { link: Some(l), .. }) => self.act(Act::Url(l), at),
                    // The program itself knows which chat it was about. Asked before the message is taken away.
                    Some(n) if n.id != 0 && !n.aumid.is_empty() => {
                        self.expect();
                        self.close(false);
                        if let Err(e) = self.to.notes.send(notify::Cmd::Open(Box::new(n))) {
                            if let notify::Cmd::Open(n) = e.0 {
                                self.show_sender(&n);
                            }
                        }
                    }
                    Some(n) => self.show_sender(&n),
                    None => {}
                }
                self.dismiss(id);
            }
            Act::NoteDismiss(id) => self.dismiss(id),
            Act::NotesClear => {
                let _ = self.to.notes.send(notify::Cmd::Clear);
                self.st.notes.clear();
                self.st.unseen.clear();
                self.st.toast = None;
                self.dirty |= topic::NOTES;
            }
            Act::CopyCode => {
                if let Some(c) = self.st.code.clone() {
                    if self.copy(&c.digits) {
                        self.st.code = Some(Code { copied: true, until: Instant::now() + Duration::from_millis(1800), ..c });
                        self.dirty |= topic::PILL;
                    }
                }
            }

            Act::EventDay(d) => {
                self.st.toast = None;
                self.open(What::Home, Some(at.monitor), None);
                self.st.event_calendar = true;
                self.st.day = d;
                self.dirty |= topic::VIEW | topic::PILL | topic::AGENDA;
            }
            Act::Day(d) => {
                self.st.day = d;
                self.dirty |= topic::VIEW;
            }
            Act::Month => {
                self.st.month ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::EventDelete(i) => {
                if i < self.st.own.len() {
                    self.st.own.remove(i);
                }
                self.events_changed();
            }
            Act::Memo(action) => self.memo_action(action, at.monitor),
            Act::Field(Field::Search) => self.click_search(at),
            Act::Field(f) => self.set_field(Some(f)),
            Act::Submit(f) => self.submit(f),
            Act::Result(i) => self.open_result(i, false, at),

            Act::Session(s) => {
                self.close(false);
                self.save();
                match s {
                    Session::Lock => util::session::lock(),
                    Session::Sleep => util::session::sleep(),
                    Session::SignOut => util::session::sign_out(),
                    Session::Restart => util::session::restart(),
                    Session::ShutDown => util::session::shut_down(),
                }
            }

            Act::Wifi(on) => {
                self.st.net.wifi = Some(on);
                if !on {
                    self.st.net.scanning = false;
                }
                let _ = self.to.net.send(net::Cmd::WifiPower(on));
                self.dirty |= topic::NET;
            }
            Act::WifiScan => {
                if self.st.net.wifi == Some(true) && !self.st.net.blocked && !self.st.net.scanning {
                    self.st.net.scanning = true;
                    self.st.gentle = true;
                    let _ = self.to.net.send(net::Cmd::ScanWifi);
                    self.dirty |= topic::NET;
                }
            }
            Act::Bluetooth(on) => {
                let _ = self.to.net.send(self.st.net.request_bt_power(on));
                self.dirty |= topic::NET;
            }
            Act::BluetoothAudio(id, connect) => {
                if let Some(cmd) = self.st.net.request_bt(id, connect) {
                    let _ = self.to.net.send(cmd);
                    self.st.gentle = true;
                    self.dirty |= topic::NET;
                }
            }
            Act::BluetoothRemove(id) => {
                if let Some(cmd) = self.st.net.request_bt_remove(id) {
                    let _ = self.to.net.send(cmd);
                    self.st.gentle = true;
                    self.dirty |= topic::NET;
                }
            }
            Act::Connect(ssid, ask) => {
                if ask {
                    self.st.drafts.insert(Field::WifiPassword, TextBox::default());
                    self.st.wifi_ask = Some(ssid);
                    self.set_field(Some(Field::WifiPassword));
                    self.dirty |= topic::VIEW;
                } else {
                    self.st.wifi_ask = None;
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, None));
                }
            }
            Act::Disconnect => {
                let _ = self.to.net.send(net::Cmd::Disconnect);
            }
            Act::Output(id) => {
                self.st.sound.device.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::Device(id));
                if self.st.outputs {
                    self.opens(&at, false);
                    self.st.outputs = false;
                }
                self.dirty |= topic::SOUND;
            }
            Act::Outputs(on) => {
                self.opens(&at, on);
                self.st.outputs = on;
                self.dirty |= topic::SOUND;
            }
            Act::Mixer => {
                self.st.mixer ^= true;
                let _ = self.to.audio.send(audio::Cmd::Watch(self.st.mixer));
                self.dirty |= topic::SOUND;
            }
            Act::Mute => {
                self.st.sound.muted ^= true;
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.dirty |= topic::SOUND;
            }
            Act::MuteApp(exe, on) => {
                for s in self.st.sound.sessions.iter_mut().filter(|s| s.exe == exe) {
                    s.muted = on;
                }
                let _ = self.to.audio.send(audio::Cmd::SessionMute(exe, on));
                self.dirty |= topic::SOUND;
            }
            Act::Mode(m) => {
                self.st.mode = Some(m);
                jobs::power(&self.link, Some(jobs::Change::Mode(m)));
                self.dirty |= topic::POWER;
            }
            Act::Plan(id) => {
                for p in &mut self.st.plans {
                    p.active = p.id == id;
                }
                jobs::power(&self.link, Some(jobs::Change::Plan(id)));
                self.dirty |= topic::POWER;
            }

            Act::Tray(i) => {
                let Some(icon) = self.st.tray.get(i) else { return };
                let identity = (icon.hwnd, icon.uid);
                let again = self.tray_click.take().is_some_and(|(k, t)| k == identity && t.elapsed() < tray::double_click_time());
                if !again {
                    self.tray_click = Some((identity, Instant::now()));
                    self.later(Tick::TrayClick, tray::double_click_time().as_millis() as u64);
                }
                self.tray_icon(i, at, if again { tray::Click::Double } else { tray::Click::Left });
            }
            Act::TrayMenu(i) => self.tray_icon(i, at, tray::Click::Right),

            Act::Wallpaper(p) => util::thread("set wallpaper", move || {
                wallpaper::set(&p);
            }),
            Act::ScreenDay(d) => {
                self.st.screen_day = d.clamp(-59, 0);
                self.dirty |= topic::VIEW | topic::SCREEN;
            }
            Act::Url(u) => {
                self.expect();
                self.close(false);
                let shot = u.starts_with("ms-screenclip:");
                util::thread("open", move || {
                    if shot {
                        // Our own panel should not be in the picture.
                        std::thread::sleep(Duration::from_millis(350));
                    }
                    util::open(&u);
                });
            }
            Act::Run(target, admin) => {
                self.expect();
                self.close(false);
                util::thread("run", move || {
                    // User declining UAC on `runas` is not an error.
                    let _ = util::run(&target, "", admin);
                });
            }
            Act::RunDialog => {
                self.expect();
                self.close(false);
                util::run_dialog();
            }
            Act::Reveal(p) => {
                self.expect();
                self.close(false);
                util::thread("open", move || util::reveal(&p));
            }
            Act::Copy(t) => {
                if self.copy(&t) {
                    self.close(true);
                    self.say(tr("Copied"), &t);
                }
            }
            Act::Elsewhere(t) => {
                self.st.drafts.insert(Field::Elsewhere, TextBox::default());
                self.set_field(None);
                self.try_out(|c| c.general.elsewhere = Some(t));
            }
            Act::Town(t) => {
                self.st.drafts.insert(Field::Town, TextBox::default());
                self.set_field(None);
                self.try_out(|c| c.weather.town = Some(t));
            }
            Act::EditScreen(key) => {
                self.st.edit_screen = key;
                self.dirty |= topic::VIEW;
            }
            Act::EditSet(name) => {
                self.set_recording(None);
                self.st.edit_set = name;
                self.st.pick_set_app = false;
                self.st.set_note.clear();
                self.dirty |= topic::VIEW;
            }
            Act::CreateSet(from_open) => self.create_set(from_open),
            Act::RunSet(name) => self.run_set(&name),
            Act::CaptureSet(name) => self.capture_set(&name),
            Act::ToggleSetAppPicker(on) => {
                self.set_recording(None);
                self.st.pick_set_app = on;
                if on {
                    self.st.drafts.insert(Field::SetAppFilter, TextBox::default());
                    self.set_field(Some(Field::SetAppFilter));
                    self.refresh_apps();
                } else if self.st.field == Some(Field::SetAppFilter) {
                    self.set_field(None);
                }
                self.dirty |= topic::VIEW;
            }
            Act::AddSetApp(set, app_id) => {
                self.set_recording(None);
                let place = self.current_place_of(&app_id).unwrap_or_default();
                self.try_out(|c| c.add_set_app(&set, &app_id, place));
                self.st.set_note.clear();
                self.dirty |= topic::VIEW;
            }
            Act::RemoveSetApp(set, app_id) => {
                self.set_recording(None);
                self.try_out(|c| c.remove_set_app(&set, &app_id));
                self.dirty |= topic::VIEW;
            }
            Act::RecordHotkey(target) => {
                self.set_field(None);
                self.st.set_note.clear();
                self.set_recording(target);
            }
            Act::ClearHotkey(name) => {
                self.set_recording(None);
                self.st.set_note.clear();
                self.try_out(|c| {
                    let _ = c.set_hotkey(&name, None);
                });
            }
            Act::RestoreSession => self.restore_session(),
            Act::RestoreWindow(index) => self.restore_session_window(index),
            Act::DropSessionWindow(index) => {
                if self.st.history.remove_previous(index) {
                    self.unsaved.windows = true;
                    self.after(Tick::Save, 400);
                    self.dirty |= topic::VIEW;
                }
            }
            Act::ClearSession => {
                if self.st.history.clear_previous() {
                    self.unsaved.windows = true;
                    self.after(Tick::Save, 400);
                    self.dirty |= topic::VIEW;
                }
            }
            Act::BrowseFolder(path) => {
                let deeper = path.len() > self.st.folder_path.len();
                self.opens(&at, deeper);
                self.st.folder_path = path.clone();
                self.st.folder_items.clear();
                self.st.folder_exists = true;
                self.st.folder_loading = true;
                jobs::folder(&self.link, path);
                self.dirty |= topic::VIEW;
            }
            Act::ChooseFolder => self.choose_folder(),
            Act::ClearSearchHistory => self.clear_search_history(),
            Act::Set(f) if at.slot == Slot::Desk || desk_menu => self.try_out(|c| f(c)),
            Act::Set(f) => self.set(|c| f(c)),
            Act::Undo => self.step_settings(false),
            Act::Redo => self.step_settings(true),
            Act::SaveTheme => self.submit(Field::ThemeName),
            Act::Save => self.keep_changes(),
            Act::SaveFile => self.choose_file(true),
            Act::LoadFile => self.choose_file(false),
            Act::BeforeFile => {
                if let Some(c) = self.st.before_file.take() {
                    self.replace_settings(c);
                    self.st.filed = tr("Everything is as it was before loading").into();
                }
            }
            Act::Leave(keep) => {
                if keep {
                    self.keep_changes();
                } else {
                    self.undo_changes();
                }
                self.close_desk();
            }
            Act::Helper(on) => self.toggle_helper(on),
            // Only an answer so far: `enable_full` acts on it.
            Act::Autostart(on) if self.run.trial && self.st.first_launch => {
                self.st.autostart = on;
                self.dirty |= topic::VIEW;
            }
            Act::Autostart(on) => {
                if let Err(e) = crate::install::set_autostart(on) {
                    self.say(tr("That did not work"), &e.message());
                }
                self.st.autostart = crate::install::autostart();
                self.dirty |= topic::VIEW;
            }
            Act::ClaudeSetup => {
                match crate::install::claude_setup() {
                    Ok(()) => self.say("Claude Code", tr("Connected. The limits appear after its next answer.")),
                    Err(e) => self.say(tr("That did not work"), &e),
                }
                self.st.claude_ready = crate::install::claude_ready();
                self.dirty |= topic::VIEW | topic::LIMITS;
            }
            Act::LookForUpdate => self.look_for_update(),
            Act::Update => {
                if let (Some(r), false) = (self.st.update.newer().cloned(), self.st.update.busy()) {
                    self.st.update.stage = Stage::Fetching(0.0);
                    self.dirty |= topic::UPDATE;
                    crate::update::fetch(&self.link, r, self.run.trial);
                }
            }
            Act::ColorPicker => {
                self.close(false);
                crate::pick::colour(&self.link, crate::pick::Target::Clipboard);
            }
            Act::PickAccent => self.pick_accent(),
            Act::OwnColour => {
                self.set_field(None);
                if self.st.settings_view.own_colour.take().is_none() && !self.st.cfg.look.accent_locked() {
                    let look = &self.st.cfg.look;
                    let hsv = crate::colour::Hsv::open(look, self.st.accent_of(look));
                    self.st.show_colour(hsv);
                    // Opening a colour from a legacy file alone is not an edit.
                    if self.st.cfg.look.custom_accent().is_none() {
                        self.try_out(|c| c.look.use_colour(hsv.colour()));
                    }
                    self.st.settings_view.reveal_fold.set(Some((Page::Colors, "own-colour")));
                } else {
                    self.st.settings_view.reveal_fold.set(None);
                }
                self.st.gentle = true;
                self.dirty |= topic::VIEW;
            }
            Act::CloseColour(preset) => {
                self.set_field(None);
                self.st.settings_view.reveal_fold.set(None);
                self.st.settings_view.own_colour = None;
                self.try_out(|c| c.look.use_preset(preset));
                self.st.gentle = true;
                self.dirty |= topic::VIEW;
            }
            Act::Quit => self.quit(),
            // The first time, the two questions of the welcome come before anything changes in Windows.
            Act::EnableFull if self.run.trial && self.st.first_launch && !matches!(self.panel(), Some(What::Welcome(2))) => {
                self.open(What::Welcome(1), Some(at.monitor), None)
            }
            Act::EnableFull => self.enable_full(),
            Act::Reload => {
                self.leave_note();
                self.stop_peek();
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).arg("--reload").spawn();
                }
            }
            Act::RestartExplorer => util::thread("explorer", || {
                let mut pids: Vec<u32> = taskbar::explorer_bars().into_iter().map(wins::pid).collect();
                pids.dedup();
                for p in pids {
                    wins::end(p);
                }
                // Windows usually starts it again by itself.
                std::thread::sleep(Duration::from_secs(3));
                if taskbar::explorer_bars().is_empty() {
                    util::run("explorer.exe", "", false);
                }
            }),
        }
    }

    fn windows_of(&self, id: &str, monitor: isize) -> Vec<isize> {
        self.st.windows_on(id, monitor).iter().map(|w| w.hwnd).collect()
    }
    /// A click on an app: start it, bring it forward, put it away, or go to its next window.
    fn app(&mut self, id: &str, monitor: isize) {
        let w = self.windows_of(id, monitor);
        let front = w.iter().position(|h| *h == self.st.active);
        let away = front.is_some_and(|i| self.st.wins.iter().any(|x| x.hwnd == w[i] && x.minimized));
        let Some(first) = w.first().copied() else {
            return self.launch(id.to_string(), false);
        };
        match front.filter(|_| !away) {
            Some(i) if w.len() == 1 => {
                self.close(false);
                self.poke(id, Poke::Dip);
                wins::minimize(w[i]);
            }
            Some(_) => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                // The one at the very back comes next, so clicking again goes through all of them.
                wins::activate(*w.last().unwrap());
            }
            None => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                wins::activate(first);
            }
        }
    }
    /// A click on something an app said: bring it forward. Unlike a click on its icon, this never puts it away.
    pub fn show(&mut self, id: &str) {
        // On whatever screen it is.
        let all: Vec<isize> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd).is_some_and(|o| o == id)).map(|w| w.hwnd).collect();
        let Some(w) = smooth_core::tasks::to_show(&all, self.st.active) else {
            return self.launch(id.to_string(), false);
        };
        self.close(false);
        self.poke(id, Poke::Hop(STEP));
        wins::activate(w);
    }
    fn launch(&mut self, id: String, admin: bool) {
        self.expect();
        self.close(false);
        self.starts(&id);
        util::thread("launch", move || {
            apps::launch(&id, admin);
        });
    }
    fn timer(&mut self, secs: i64, focus: bool) {
        self.st.timer = Some(Timer { total: secs, ends: Instant::now() + Duration::from_secs(secs.max(1) as u64), paused: None, focus });
        self.cancel(Tick::Second);
        self.dirty |= topic::TIMER;
        if self.panel() == Some(&What::Start) {
            self.close(true);
        }
    }
    /// Start answering a notification: directly on the music island when pressed there
    /// and the island is on the bar, or in the Home panel otherwise.
    pub fn start_reply(&mut self, n: notify::Note, from_island: bool, monitor: isize, from: Rect) {
        let on_island = from_island && self.st.cfg.bar.shows(smooth_core::config::Island::Pill);
        if self.st.toast.as_ref().is_some_and(|t| t.note.id == n.id) {
            self.st.toast = None;
        }
        self.st.sent_until = None;
        if on_island {
            self.clear_app_volume();
            self.clear_tray_menu();
            self.close_menu();
            self.shown.tip = None;
            self.cancel(Tick::Unhover);
            if self.shown.panel.is_some() {
                self.close(false);
            }
            self.st.unseen.remove(n.id);
            self.st.monitor = monitor;
            self.st.replying = Some(Replying { note: n, stage: ReplyStage::Editing, where_: ReplyWhere::Island(monitor) });
            self.st.drafts.insert(Field::Reply, TextBox::default());
            self.show_focus(None);
            self.set_field(Some(Field::Reply));
            self.desk_left = true;
            self.take_keyboard(monitor);
            self.dirty |= topic::NOTES | topic::PILL | topic::EDIT | topic::VIEW;
        } else {
            if !self.is_open(&What::Home, monitor) || self.soft {
                self.open(What::Home, Some(monitor), Some(from));
            }
            self.st.tab = Tab::Notes;
            self.mark_notes_seen();
            self.st.replying = Some(Replying { note: n, stage: ReplyStage::Editing, where_: ReplyWhere::Home });
            self.st.drafts.insert(Field::Reply, TextBox::default());
            self.show_focus(None);
            self.set_field(Some(Field::Reply));
            self.dirty |= topic::NOTES | topic::EDIT | topic::VIEW;
        }
    }
    pub fn cancel_reply(&mut self) {
        self.end_reply(true);
    }
    pub fn cancel_reply_quiet(&mut self) {
        self.end_reply(false);
    }
    fn end_reply(&mut self, back: bool) {
        let Some(where_) = self.st.replying.as_ref().filter(|r| r.stage != ReplyStage::Sending).map(|r| r.where_) else { return };
        if self.st.field == Some(Field::Reply) {
            self.set_field(None);
        }
        self.st.replying = None;
        self.st.drafts.remove(&Field::Reply);
        self.st.gentle = true;
        self.dirty |= topic::NOTES | topic::PILL | topic::VIEW;
        if back && matches!(where_, ReplyWhere::Island(_)) && self.shown.panel.is_none() && self.shown.menu.is_none() {
            self.hand_back();
        }
    }
    pub fn dismiss(&mut self, id: u32) {
        if id != 0 {
            let _ = self.to.notes.send(notify::Cmd::Remove(id));
            self.st.notes.retain(|n| n.id != id);
            self.st.unseen.remove(id);
        }
        if self.st.toast.as_ref().is_some_and(|t| t.note.id == id) {
            self.st.toast = None;
        }
        self.dirty |= topic::NOTES;
    }
    fn tray_icon(&mut self, i: usize, at: At, c: tray::Click) {
        // Keyboard users can have their pointer on an entirely different monitor.
        if let (Some(t), Some(screen)) = (self.st.tray.get(i).cloned(), self.screen(at.monitor)) {
            let x = screen.m.x + (at.x * screen.scale).round() as i32;
            let y = screen.m.y + (at.y * screen.scale).round() as i32;
            let x = x.clamp(screen.m.x, screen.m.x + screen.m.w.max(1) - 1);
            let y = y.clamp(screen.m.y, screen.m.y + screen.m.h.max(1) - 1);
            // Some programs open their menu with the left button too.
            if c == tray::Click::Right || self.shown.panel.is_none() {
                self.begin_tray_menu(screen.input, t.hwnd, tray::owner_pid(&t));
            }
            tray::click(&t, c, x, y);
        }
    }
    pub fn copy(&self, t: &str) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
        clipboard::write(self.link_host(), &clipboard::Clip::Text(t.into()))
    }
    fn todos_changed(&mut self) {
        self.unsaved.todos = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS;
    }
    fn events_changed(&mut self) {
        self.later(Tick::EventReminder, 0);
        self.unsaved.own = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::AGENDA;
    }

    /// Enter in a field, or the button next to it.
    pub fn submit(&mut self, f: Field) {
        let text = self.st.draft(f).trim().to_string();
        let clear = |a: &mut App| {
            a.st.drafts.insert(f, TextBox::default());
            a.dirty |= topic::EDIT;
        };
        match f {
            Field::Reply => {
                if text.is_empty() || !self.st.cfg.alerts.reply {
                    return;
                }
                let Some((where_, stage, note)) = self.st.replying.as_ref().map(|r| (r.where_, r.stage, r.note.clone())) else { return };
                let allowed = match where_ {
                    ReplyWhere::Home => self.panel() == Some(&What::Home) && self.st.tab == Tab::Notes,
                    ReplyWhere::Island(_) => self.shown.panel.is_none() && self.st.ringing.is_none(),
                };
                if !allowed || matches!(stage, ReplyStage::Sending | ReplyStage::Sent(_)) {
                    return;
                }
                let sent = !cfg!(test) && !self.run.hands_off && self.to.notes.send(notify::Cmd::Reply(Box::new(note), text)).is_ok();
                if let Some(r) = &mut self.st.replying {
                    r.stage = if sent { ReplyStage::Sending } else { ReplyStage::Failed };
                }
                if sent {
                    self.show_focus(None);
                    self.set_field(None);
                }
                self.st.gentle = true;
                self.dirty |= topic::NOTES | topic::PILL;
            }
            Field::BookName | Field::RemindTime => self.submit_memo(f, &text),
            Field::FindSetting => {
                if let Some(hit) = crate::views::settings::matches(&self.st, &text).get(self.st.find.selected) {
                    self.act(hit.act(), self.keyboard());
                }
            }
            Field::NoteSearch | Field::Search | Field::Filter | Field::Clips | Field::Note => {}
            Field::Todo | Field::Agenda => {
                let today = self.st.today();
                let Some(e) = quickadd::parse(&text, today) else { return };
                // On another day's page a day has to be named only to mean a different one.
                let day = if f == Field::Agenda && e.day == today { self.st.day } else { e.day };
                match (f, e.minutes) {
                    (Field::Todo, None) => {
                        self.st.todos.push(Todo { text: e.title, done: false, day });
                        self.todos_changed();
                    }
                    (_, m) => {
                        self.st.own.push(OwnEvent { all_day: Some(m.is_none()), title: e.title, start: day.at(m.unwrap_or(0)) });
                        self.events_changed();
                        if f == Field::Todo {
                            self.st.day = day;
                        }
                    }
                }
                clear(self);
            }
            Field::Timer => {
                if let Some(s) = quickadd::duration(&text) {
                    clear(self);
                    self.set_field(None);
                    self.timer(s, false);
                }
            }
            Field::Alarm => {
                if let Some((hour, minute, label)) = smooth_core::alarms::Alarms::parse_input(&text) {
                    self.st.alarms.add(hour, minute, label, 0);
                    clear(self);
                    self.set_field(None);
                    self.st.gentle = true;
                    self.alarms_changed();
                }
            }
            Field::WifiPassword => {
                if let Some(ssid) = self.st.wifi_ask.take() {
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, Some(self.st.draft(f).to_string())));
                }
                clear(self);
                self.set_field(None);
                self.dirty |= topic::VIEW;
            }
            Field::Elsewhere => {
                if let Some(t) = self.st.places.as_ref().and_then(|v| v.first()).cloned() {
                    clear(self);
                    self.set_field(None);
                    self.try_out(|c| c.general.elsewhere = Some(t));
                }
            }
            Field::Town => {
                if let Some(t) = self.st.towns.first().cloned() {
                    clear(self);
                    self.set_field(None);
                    self.try_out(|c| c.weather.town = Some(t));
                }
            }
            Field::Calendar => {
                let url = text.replacen("webcal://", "https://", 1);
                if url.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if url.starts_with("https://") {
                    clear(self);
                    self.set_field(None);
                    self.try_out(|c| {
                        if !c.feeds.calendars.contains(&url) {
                            c.feeds.calendars.push(url)
                        }
                    });
                }
            }
            Field::Limits => {
                // Explorer copies paths in quotes.
                let from = text.trim().trim_matches('"').to_string();
                if from.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if from.starts_with("https://") || std::path::Path::new(&from).is_file() {
                    clear(self);
                    self.set_field(None);
                    self.try_out(|c| {
                        if !c.ai.sources.contains(&from) {
                            c.ai.sources.push(from)
                        }
                    });
                } else if !from.is_empty() {
                    self.say(tr("There is no such file"), &from);
                }
            }
            Field::ThemeName => {
                if text.is_empty() || text.chars().any(char::is_control) || self.st.cfg.has_theme(&text) {
                    self.set_field(Some(f));
                    if let Some(t) = self.st.drafts.get_mut(&f) {
                        t.select_all();
                    }
                    self.dirty |= topic::EDIT;
                    return;
                }
                self.acted = Some(Instant::now());
                self.try_out(|c| { c.save_theme(&text); });
                clear(self);
                self.set_field(None);
            }
            Field::SetName => self.create_set(false),
            Field::SetAppFilter => {}
            Field::FolderName => {
                let _ = self.finish_folder_rename();
            }
            Field::Name | Field::Font | Field::Github | Field::ColourCode => self.set_field(None),
        }
    }
    /// Fields that hold a setting take effect when they are left.
    pub fn commit_field(&mut self) {
        let Some(f) = self.st.field else { return };
        let t = self.st.draft(f).trim().to_string();
        match f {
            Field::Name => self.try_out_grouped(Some(UndoGroup::Field(f)), |c| c.general.name = t),
            Field::Font => self.try_out_grouped(Some(UndoGroup::Field(f)), |c| c.look.font = t),
            Field::ColourCode => {
                if let Some(colour) = crate::colour::code(&t) {
                    self.apply_colour(colour, Some(UndoGroup::Field(f)));
                }
            }
            Field::Github => {
                // A pasted address of the profile is fine too.
                let name = t.trim_end_matches('/').rsplit(['/', '@']).next().unwrap_or("").to_string();
                self.try_out_grouped(Some(UndoGroup::Field(f)), |c| c.feeds.github = name)
            }
            Field::FolderName => self.commit_or_cancel_folder_rename(),
            _ => {}
        }
    }

    /// Open the inline name field on a Start folder with its current name selected.
    pub fn start_folder_rename(&mut self, name: String) {
        if self.st.renaming_folder.is_some() {
            self.commit_or_cancel_folder_rename();
        }
        let saved = crate::views::start::saved_pinned(&self.st);
        if !crate::views::start::folders(&saved).contains(&name.as_str()) {
            return;
        }
        self.show_focus(None);
        self.st.renaming_folder = Some(name.clone());
        self.st.folder_error = None;
        let mut tb = TextBox::new(&name);
        tb.select_all();
        self.st.drafts.insert(Field::FolderName, tb);
        self.st.field = Some(Field::FolderName);
        self.dirty |= topic::EDIT | topic::VIEW;
    }

    /// Commit the inline Start folder rename. Returns `false` when a taken/invalid name keeps the field open.
    pub fn finish_folder_rename(&mut self) -> bool {
        use crate::views::start::{rename_folder, saved_pinned, RenameError};
        let Some(old_name) = self.st.renaming_folder.clone() else {
            return true;
        };
        let raw = self.st.draft(Field::FolderName).to_string();
        let saved = saved_pinned(&self.st);
        match rename_folder(saved.clone(), &old_name, &raw) {
            Ok((pins, new_name)) => {
                self.st.renaming_folder = None;
                self.st.folder_error = None;
                self.st.drafts.remove(&Field::FolderName);
                if self.st.folder.as_deref() == Some(old_name.as_str()) {
                    self.st.folder = Some(new_name);
                }
                if self.st.field == Some(Field::FolderName) {
                    self.st.field = Some(Field::Search);
                }
                if pins != saved {
                    self.set(|c| c.bar.start_pins = Some(pins));
                }
                self.dirty |= topic::APPS | topic::EDIT | topic::VIEW;
                true
            }
            Err(RenameError::Empty | RenameError::Missing) => {
                self.cancel_folder_rename();
                true
            }
            Err(err @ (RenameError::Taken | RenameError::Invalid)) => {
                self.st.folder_error = Some(err);
                self.st.field = Some(Field::FolderName);
                if let Some(t) = self.st.drafts.get_mut(&Field::FolderName) {
                    t.select_all();
                }
                self.dirty |= topic::EDIT | topic::VIEW;
                false
            }
        }
    }

    /// Leave the inline Start folder rename without changing the folder's name.
    pub fn cancel_folder_rename(&mut self) {
        self.st.renaming_folder = None;
        self.st.folder_error = None;
        self.st.drafts.remove(&Field::FolderName);
        if self.st.field == Some(Field::FolderName) {
            self.st.field = Some(Field::Search);
        }
        self.dirty |= topic::EDIT | topic::VIEW;
    }

    /// Commit a valid folder rename, or revert if empty/taken/invalid (used when leaving Start).
    pub fn commit_or_cancel_folder_rename(&mut self) {
        if !self.finish_folder_rename() {
            self.cancel_folder_rename();
        }
    }

    fn apply_colour(&mut self, colour: smooth_core::color::Color, group: Option<UndoGroup>) {
        let Some(hsv) = self.st.settings_view.own_colour else { return };
        // Leaving the field untouched must not snap the handles to rounded RGB.
        if hsv.colour().hex() != colour.hex() {
            self.st.show_colour(hsv.from_colour(colour));
            self.try_out_grouped(group, |c| c.look.use_colour(colour));
        } else {
            self.st.show_colour(hsv);
        }
    }

    /// The colour under the pointer, and the click that takes it.
    pub fn picked(&mut self, target: crate::pick::Target, p: Option<(smooth_core::color::Color, i32, i32, bool)>) {
        self.shown.picker = None;
        self.dirty |= topic::VIEW;
        if matches!(target, crate::pick::Target::Accent) && p.is_none_or(|(_, _, _, taken)| taken) {
            self.end_accent_pick();
            if let Some((colour, ..)) = p {
                self.apply_colour(colour, None);
            }
            return;
        }
        let Some((c, x, y, taken)) = p else { return };
        let hex = c.hex();
        if taken {
            self.copy(&hex);
            self.keep(StashKind::Text(hex.clone()));
            self.say(tr("Copied"), &hex);
        } else {
            self.cursor_tip(hex, x, y);
        }
    }

    /// To-dos ticked off before today have done their duty.
    pub fn tidy(&mut self) {
        let today = self.st.today();
        self.st.todos.retain(|t| !(t.done && t.day < today));
        let old = self.st.now - 90 * 86400;
        self.st.own.retain(|e| e.start > old);
    }
}
