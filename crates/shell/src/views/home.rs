//! The pill's main panel: music, timer, things kept, the day.
use super::bar::{greeting, music_color};
use crate::state::*;
use crate::ui::*;
use smooth_compose::Align;
use smooth_core::date::{clock, countdown, minutes};
use smooth_core::i18n::{capital, long_date, month, tr, weekday_short};
use smooth_core::stash::StashKind;
use smooth_core::{rect, Rect};

const W: f32 = 456.0;
const PAD: f32 = 18.0;
const LIST: f32 = 186.0;

fn tabs(st: &State) -> Vec<Tab> {
    let h = &st.cfg.home;
    let notes = h.notifications || st.home_replying() || st.sent_until.is_some();
    [(h.stash, Tab::Stash), (h.todo, Tab::Todo), (notes, Tab::Notes)].into_iter().filter(|t| t.0).map(|t| t.1).collect()
}
/// The tab on show; the chosen one may have been switched off.
pub fn tab(st: &State) -> Option<Tab> {
    let t = tabs(st);
    t.iter().copied().find(|x| *x == st.tab).or(t.first().copied())
}
fn weeks(st: &State) -> usize {
    if !st.month {
        return 1;
    }
    let first = smooth_core::date::Date::new(st.day.y, st.day.m, 1);
    let start = first.week_start(st.cfg.general.week_starts_monday);
    ((first.days() - start.days()) as usize + first.month_len() as usize).div_ceil(7)
}
fn agenda_height(st: &State) -> f32 {
    let n = st.agenda(st.day).len();
    if n == 0 {
        40.0
    } else {
        n.min(4) as f32 * 40.0
    }
}

/// So many alarms are listed at once.
pub const ALARMS: usize = 3;

fn clock_tools_height(st: &State) -> f32 {
    let ring = if st.ringing.is_some() { 48.0 + 8.0 } else { 0.0 };
    let switch = 32.0 + 8.0;
    let body = match st.clock_tool {
        ClockTool::Timer | ClockTool::Stopwatch => 52.0,
        ClockTool::Alarm => {
            let n = st.alarms.items.len();
            50.0 + if n == 0 { 28.0 } else { 6.0 + n.min(ALARMS) as f32 * 40.0 + if n > ALARMS { 28.0 } else { 0.0 } }
        }
    };
    ring + switch + body
}

/// What stands under one another, where each part begins, and how high it all is.
pub fn stack(st: &State) -> (Vec<(u8, f32)>, f32) {
    let h = &st.cfg.home;
    let calendar = 34.0 + 22.0 + weeks(st) as f32 * 40.0 + 8.0 + agenda_height(st) + 8.0 + 40.0 + PAD - 4.0;
    let parts = [
        (st.trial, 46.0 + 10.0),
        (h.media && st.shown_track().is_some(), 116.0 + 10.0),
        (h.timer, clock_tools_height(st) + 10.0),
        (tab(st).is_some(), 36.0 + 10.0 + LIST + 10.0),
        (h.calendar || st.event_calendar, calendar),
    ];
    let mut y = PAD + 50.0 + 12.0;
    let mut at = vec![];
    for (i, (_, high)) in parts.into_iter().enumerate().filter(|(_, p)| p.0) {
        at.push((i as u8, y));
        y += high;
    }
    (at, y)
}
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    (W, stack(st).1.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let h = &st.cfg.home;
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(50.0);
    a.cut_top(12.0);
    let set = head.cut_right(36.0);
    ui.icon_button(set.center(34.0, 34.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
    if let Some(r) = st.update.newer() {
        let b = head.cut_right(36.0).center(30.0, 30.0);
        ui.p.fill(b, 15.0, c.accent.alpha(0.18));
        ui.p.icon(g::DOWNLOAD, b, 14.0, c.accent);
        ui.spot(b, &tr("Update to {}").replace("{}", &r.version.to_string()), 15.0, Act::Open(What::Update));
        head.cut_right(8.0);
    }
    if let Some((town, there)) = st.elsewhere() {
        // Two clocks side by side, and below each where it is.
        let day = smooth_core::date::Date::of(there);
        let name = if day == st.today() { town.name.clone() } else { format!("{}, {}", town.name, weekday_short(day.weekday())) };
        let size = if st.h24() { 23.0 } else { 17.0 };
        // The own town is known from the weather.
        let here = st.cfg.weather.town.as_ref().map_or(tr("Here"), |t| &t.name);
        for (at, name) in [(st.now, here), (there, &name)] {
            let time = st.clock(minutes(at));
            let w = ui.p.measure(&time, size, 600).max(ui.p.measure(name, 11.0, 400).min(96.0)) + 4.0;
            let r = head.cut_right(w);
            ui.center(&time, rect(r.x, r.y + 2.0, r.w, 28.0), size, 600, c.text);
            ui.center(name, rect(r.x, r.y + 30.0, r.w, 16.0), 11.0, 400, c.dim);
            head.cut_right(12.0);
        }
    } else {
        let time = st.clock(minutes(st.now));
        let w = ui.p.measure(&time, 30.0, 600) + 6.0;
        ui.right(&time, head.cut_right(w), 30.0, 600, c.text);
        head.cut_right(10.0);
    }
    ui.text(&greeting(st), rect(head.x, head.y + 2.0, head.w, 26.0), 19.0, 600, c.text);
    ui.text(&capital(&long_date(st.today())), rect(head.x, head.y + 28.0, head.w, 18.0), 12.5, 400, c.dim);

    if st.trial {
        let banner = a.cut_top(46.0);
        a.cut_top(10.0);
        ui.p.fill(banner, 15.0, c.accent.alpha(0.16));
        ui.p.stroke(banner, 15.0, 1.0, c.accent.alpha(0.42));
        let mut r = banner.inset(10.0, 7.0);
        let full_lbl = tr("Enable fully");
        let full_w = ui.p.measure(full_lbl, 13.0, 600).ceil() + 26.0;
        ui.button(r.cut_right(full_w), None, full_lbl, Kind::Primary, Act::EnableFull);
        r.cut_right(6.0);
        let quit_lbl = tr("Quit");
        let quit_w = ui.p.measure(quit_lbl, 13.0, 600).ceil() + 24.0;
        ui.button(r.cut_right(quit_w), None, quit_lbl, Kind::Normal, Act::Quit);
        r.cut_right(8.0);
        ui.text(tr("Try-first mode"), r, 13.0, 600, c.text);
    }

    if h.media && st.shown_track().is_some() {
        media(ui, a.cut_top(116.0));
        a.cut_top(10.0);
    }
    if h.timer {
        clock_tools(ui, a.cut_top(clock_tools_height(st)));
        a.cut_top(10.0);
    }
    if let Some(on) = tab(st) {
        let items: Vec<_> = tabs(st)
            .into_iter()
            .map(|t| {
                let (name, n) = match t {
                    Tab::Stash => (tr("Stash"), 0),
                    Tab::Todo => (tr("To do"), st.todos.iter().filter(|t| !t.done).count()),
                    Tab::Notes => (tr("Notifications"), st.unread()),
                };
                (if n > 0 { format!("{name}  {n}") } else { name.to_string() }, t == on, Act::Tab(t))
            })
            .collect();
        ui.segments(a.cut_top(36.0), &items);
        a.cut_top(10.0);
        let mut list = a.cut_top(LIST);
        a.cut_top(10.0);
        if on == Tab::Todo {
            ui.field(list.cut_bottom(36.0), Field::Todo, tr("Add a to-do"), Some(g::ADD), 13.0);
            list.cut_bottom(6.0);
        }
        if on == Tab::Notes && st.sent_until.is_some() {
            let banner = list.cut_top(30.0);
            ui.center(tr("Sent"), banner, 13.0, 600, c.accent);
        }
        let rows = rows(st, on);
        if let Some(reply) = st.replying.as_ref().filter(|r| r.where_ == ReplyWhere::Home && on == Tab::Notes) {
            reply_to(ui, list, reply);
        } else if rows == 0 {
            match on {
                Tab::Stash => ui.empty(list, g::STASH, tr("Nothing here yet"), tr("What you copy waits here for you")),
                Tab::Todo => ui.empty(list, g::TODO, tr("All done"), tr("Write down what you must not forget")),
                Tab::Notes if st.notes_denied => {
                    ui.empty(rect(list.x, list.y, list.w, list.h - 40.0), g::BELL, tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"));
                    let b = rect(list.cx() - 80.0, list.bottom() - 44.0, 160.0, 32.0);
                    ui.button(b, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
                }
                Tab::Notes => ui.empty(list, g::BELL, tr("No notifications"), tr("Enjoy the quiet")),
            }
        } else {
            if on == Tab::Notes {
                let mut bar = list.cut_top(34.0);
                let label = tr("Clear everything");
                let w = (ui.p.measure(label, 13.0, 600).ceil() + 42.0).min(bar.w);
                ui.button(bar.cut_right(w).center(w, 28.0), Some(g::DELETE), label, Kind::Normal, st.notes_clear_act());
            }
            let extra = if on == Tab::Stash { 34.0 } else { 0.0 };
            ui.out.body = Some((list, rows as f32 * row_height(on) + extra));
        }
    }
    if h.calendar || st.event_calendar {
        calendar(ui, a);
    }
}

/// Pin the selected row to the top of the list while editing. Its field stays
/// visible even when the list was scrolled or another message arrives.
fn reply_to(ui: &mut Ui, mut a: Rect, reply: &Replying) {
    let (n, c) = (&reply.note, ui.c);
    let mut row = a.cut_top(64.0).inset(6.0, 0.0);
    ui.sender(n, row.cut_left(36.0).center(32.0, 32.0));
    row.cut_left(10.0);
    let title = if n.app.is_empty() || n.title == n.app { n.title.clone() } else { format!("{} · {}", n.app, n.title) };
    ui.text(&title, row.cut_top(24.0), 13.0, 600, c.text);
    ui.p.text(&n.body, row, smooth_compose::TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: true });
    a.cut_top(6.0);
    if reply.stage == ReplyStage::Sending {
        ui.center(tr("Sending…"), a.cut_top(36.0), 13.0, 600, c.dim);
        return;
    }
    let placeholder = n.reply.as_ref().map(|r| r.placeholder.as_str()).filter(|s| !s.is_empty()).unwrap_or(tr("Reply"));
    ui.field(a.cut_top(36.0), Field::Reply, placeholder, None, 13.0);
    let message = a.cut_top(32.0);
    if reply.stage == ReplyStage::Failed {
        ui.text(tr("Could not be sent, open the program"), message, 12.5, 600, c.text);
    }
    let mut buttons = a.cut_top(34.0);
    let send = buttons.cut_right(ui.p.measure(tr("Send"), 13.0, 600).ceil() + 30.0);
    if ui.st.draft(Field::Reply).trim().is_empty() {
        ui.center(tr("Send"), send, 13.0, 600, c.faint);
    } else {
        ui.button(send, None, tr("Send"), Kind::Primary, Act::Submit(Field::Reply));
    }
    buttons.cut_right(6.0);
    ui.button(buttons.cut_right(96.0), None, tr("Cancel"), Kind::Normal, Act::CancelReply);
}

fn media(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = st.shown_track() else { return };
    let live = st.track.is_some();
    let tint = music_color(st);
    ui.p.fill_gradient(r, 18.0, &[(0.0, tint.alpha(0.26)), (1.0, tint.alpha(0.07))], true);
    let mut a = r.inset(12.0, 12.0);
    let cover = a.cut_left(92.0);
    ui.spot(cover, tr("Open player"), 13.0, Act::ShowPlayer);
    match st.shown_cover() {
        Some(k) => ui.p.image(&k.1, cover, 13.0, 1.0),
        None => {
            ui.p.fill(cover, 13.0, c.track);
            let icon_id = st.player_app(&t.app).unwrap_or_else(|| t.app.clone());
            ui.picture(&IconRef::App(icon_id), cover.center(44.0, 44.0));
        }
    }
    a.cut_left(14.0);
    let mut top = a.cut_top(40.0);
    if live && t.sources > 1 {
        let b = top.cut_right(30.0);
        ui.icon_button(rect(b.x, b.y, 28.0, 28.0), g::CAST, tr("Another player"), Act::Media(smooth_platform::media::Cmd::Other));
    }
    ui.spot(top, &format!("{} · {}", tr("Open player"), t.title), 7.0, Act::ShowPlayer);
    ui.text(&t.title, rect(top.x, top.y, top.w, 21.0), 14.5, 600, c.text);
    ui.text(if t.artist.is_empty() { tr("Unknown artist") } else { &t.artist }, rect(top.x, top.y + 20.0, top.w, 18.0), 12.5, 400, c.dim);
    let mut keys = a.cut_bottom(32.0);
    let now = t.now();
    if t.duration > 0.0 {
        let line = rect(a.x, a.y + 3.0, a.w, 14.0);
        let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
        let v = (now / t.duration) as f32;
        ui.p.fill(bar, 2.0, c.track);
        ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), 2.0, if live { tint } else { tint.alpha(0.5) });
        if live && t.can_seek {
            ui.p.circle(bar.x + bar.w * v, bar.cy(), 5.0, tint.mix(c.text, 0.3));
            let s = ui.spot(line, tr("Position"), 0.0, Act::Slide(Slide::Seek));
            s.role = Role::Slider;
            s.glow = None;
            s.value = v;
        }
        let w = 56.0;
        ui.text(&countdown(now as i64), keys.cut_left(w), 11.5, 400, c.dim);
        ui.right(&countdown(t.duration as i64), keys.cut_right(w), 11.5, 400, c.dim);
    }
    if !live {
        let k = keys.center(32.0, 32.0);
        ui.p.circle(k.cx(), k.cy(), 16.0, c.text);
        let ink = if c.dark { smooth_core::color::rgb(0x111114) } else { smooth_core::color::Color::WHITE };
        ui.p.icon(g::PLAY, k, 14.0, ink);
        ui.spot(k, tr("Open player"), 16.0, Act::ShowPlayer);
        return;
    }
    use smooth_platform::media::{Cmd, Repeat};
    let (shuffle, repeat) = t.playback_modes();
    if shuffle.is_none() && repeat.is_none() {
        transport_keys(ui, keys, t.playing, t.can_prev.then_some(Cmd::Prev), Some(Cmd::Toggle), t.can_next.then_some(Cmd::Next));
        return;
    }

    // Five 32-point targets with 3-point gaps fit between the two times.
    let key = |n: f32| keys.center(32.0, 32.0).offset(n * 35.0, 0.0);
    let mode = |ui: &mut Ui, b: Rect, glyph: char, label: &str, on: bool, cmd: Cmd| {
        ui.p.icon(glyph, b, 16.0, if on { tint } else { c.faint });
        if on {
            ui.p.circle(b.cx(), b.bottom() - 4.0, 1.8, tint);
        }
        let s = ui.spot(b, label, 16.0, Act::Media(cmd));
        s.tip = Some(label.into());
        if matches!(cmd, Cmd::Shuffle(_)) {
            s.role = Role::Toggle(on);
        }
    };
    if let Some(on) = shuffle {
        mode(ui, key(-2.0), g::SHUFFLE, tr("Shuffle"), on, Cmd::Shuffle(!on));
    }
    if t.can_prev {
        ui.icon_button(key(-1.0), g::PREV, tr("Previous"), Act::Media(Cmd::Prev));
    }
    transport_keys(ui, keys, t.playing, None, Some(Cmd::Toggle), None);
    if t.can_next {
        ui.icon_button(key(1.0), g::NEXT, tr("Next"), Act::Media(Cmd::Next));
    }
    if let Some(current) = repeat {
        let (glyph, label, next) = match current {
            Repeat::List => (g::REPEAT, tr("Repeat all"), Repeat::Track),
            Repeat::Track => (g::REPEAT_ONE, tr("Repeat one"), Repeat::None),
            _ => (g::REPEAT, tr("Repeat"), Repeat::List),
        };
        mode(ui, key(2.0), glyph, label, current != Repeat::None, Cmd::Repeat(next));
    }
}

pub(super) fn transport_keys(
    ui: &mut Ui,
    keys: Rect,
    playing: bool,
    prev: Option<smooth_platform::media::Cmd>,
    toggle: Option<smooth_platform::media::Cmd>,
    next: Option<smooth_platform::media::Cmd>,
) {
    let c = ui.c;
    let m = keys.center(128.0, 32.0);
    let [p, k, n] = [0.0, 48.0, 96.0].map(|x| rect(m.x + x, m.y, 32.0, 32.0));
    if let Some(cmd) = prev {
        ui.icon_button(p, g::PREV, tr("Previous"), Act::Media(cmd));
    }
    if let Some(cmd) = toggle {
        ui.p.circle(k.cx(), k.cy(), 16.0, c.text);
        let ink = if c.dark { smooth_core::color::rgb(0x111114) } else { smooth_core::color::Color::WHITE };
        ui.p.icon(if playing { g::PAUSE } else { g::PLAY }, k, 14.0, ink);
        ui.spot(k, if playing { tr("Pause") } else { tr("Play") }, 16.0, Act::Media(cmd));
    }
    if let Some(cmd) = next {
        ui.icon_button(n, g::NEXT, tr("Next"), Act::Media(cmd));
    }
}

fn clock_tools(ui: &mut Ui, mut r: Rect) {
    let (st, c) = (ui.st, ui.c);
    if let Some(ring) = &st.ringing {
        let banner = r.cut_top(48.0);
        r.cut_top(8.0);
        ui.p.fill(banner, 15.0, c.warn.alpha(0.18));
        ui.p.stroke(banner, 15.0, 1.0, c.warn.alpha(0.45));
        let mut a = banner.inset(10.0, 8.0);
        ui.p.icon(g::BELL, a.cut_left(22.0), 15.0, c.warn);
        a.cut_left(8.0);
        let stop_lbl = tr("Stop");
        let stop_w = ui.p.measure(stop_lbl, 13.0, 600).ceil() + 26.0;
        ui.button(a.cut_right(stop_w), None, stop_lbl, Kind::Primary, Act::AlarmDismiss);
        a.cut_right(6.0);
        let snooze_lbl = tr("Snooze");
        let snooze_w = ui.p.measure(snooze_lbl, 13.0, 600).ceil() + 26.0;
        ui.button(a.cut_right(snooze_w), None, snooze_lbl, Kind::Normal, Act::AlarmSnooze);
        a.cut_right(8.0);
        let time = st.clock(ring.hour as i64 * 60 + ring.minute as i64);
        let title = if ring.label.is_empty() { format!("{} {time}", tr("Alarm")) } else { format!("{time} · {}", ring.label) };
        ui.text(&title, a, 13.5, 600, c.text);
    }
    let items = [
        (tr("Timer").to_string(), st.clock_tool == ClockTool::Timer, Act::ClockTool(ClockTool::Timer)),
        (tr("Stopwatch").to_string(), st.clock_tool == ClockTool::Stopwatch, Act::ClockTool(ClockTool::Stopwatch)),
        (tr("Alarms").to_string(), st.clock_tool == ClockTool::Alarm, Act::ClockTool(ClockTool::Alarm)),
    ];
    ui.segments(r.cut_top(32.0), &items);
    r.cut_top(8.0);
    match st.clock_tool {
        ClockTool::Timer => timer(ui, r),
        ClockTool::Stopwatch => stopwatch(ui, r),
        ClockTool::Alarm => alarms(ui, r),
    }
}

fn stopwatch(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(12.0, 9.0);
    let running = st.stopwatch.running();
    let active = st.stopwatch.active();
    ui.p.icon(g::CLOCK, a.cut_left(22.0), 16.0, if running { c.accent } else { c.dim });
    a.cut_left(10.0);
    let text = smooth_core::alarms::format_stopwatch(st.stopwatch.secs());
    ui.text(&text, a.cut_left(96.0), 20.0, 600, c.text);
    if active {
        let reset_lbl = tr("Reset");
        let rw = ui.p.measure(reset_lbl, 12.5, 600).ceil() + 24.0;
        ui.button(a.cut_right(rw), None, reset_lbl, Kind::Normal, Act::StopwatchReset);
        a.cut_right(6.0);
    }
    let (gl, lbl) = if running { (g::PAUSE, tr("Pause")) } else if active { (g::PLAY, tr("Resume")) } else { (g::PLAY, tr("Begin")) };
    let bw = ui.p.measure(lbl, 12.5, 600).ceil() + 44.0;
    ui.button(a.cut_right(bw), Some(gl), lbl, Kind::Primary, Act::StopwatchToggle);
}

fn alarms(ui: &mut Ui, mut r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let add_card = r.cut_top(50.0);
    ui.card(add_card);
    let mut a = add_card.inset(10.0, 8.0);
    let add_w = ui.p.measure(tr("Add"), 13.0, 600).ceil() + 46.0;
    ui.button(a.cut_right(add_w), Some(g::ADD), tr("Add"), Kind::Primary, Act::Submit(Field::Alarm));
    a.cut_right(8.0);
    ui.spot(a, tr("Alarm"), 10.0, Act::Field(Field::Alarm)).role = Role::Field;
    ui.p.icon(g::BELL, a.cut_left(20.0), 15.0, c.dim);
    a.cut_left(6.0);
    ui.edit(a, Field::Alarm, tr("Alarm: 07:30 Wake up…"), 13.0);

    if st.alarms.items.is_empty() {
        ui.text(tr("No alarms yet"), r.inset(6.0, 4.0), 12.0, 400, c.faint);
        return;
    }
    r.cut_top(6.0);
    let n = st.alarms.items.len();
    if n > ALARMS {
        // None may stay out of reach: it would ring and could not be turned off.
        let label = format!("{}: {}", tr("More alarms"), n - ALARMS);
        ui.button(r.cut_bottom(28.0).inset(0.0, 1.0), None, &label, Kind::Quiet, Act::AlarmMore);
    }
    let pages = n.div_ceil(ALARMS);
    let from = (st.alarm_from / ALARMS % pages) * ALARMS;
    for alarm in st.alarms.items.iter().skip(from).take(ALARMS) {
        let row = r.cut_top(40.0).inset(0.0, 2.0);
        ui.p.fill(row, 12.0, c.card);
        let mut inner = row.inset(12.0, 0.0);
        ui.icon_button(inner.cut_right(28.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::AlarmDelete(alarm.id));
        inner.cut_right(6.0);
        let tog = inner.cut_right(46.0);
        ui.toggle(tog, 0.0, 12.0, alarm.enabled, &format!("{} {}", tr("Alarm"), st.clock(alarm.minutes())), Act::AlarmToggle(alarm.id)).glow = None;
        inner.cut_right(8.0);
        let time = st.clock(alarm.minutes());
        let tw = ui.p.measure(&time, 14.0, 600).ceil() + 8.0;
        let col = if alarm.enabled { c.text } else { c.faint };
        ui.text(&time, inner.cut_left(tw), 14.0, 600, col);
        let label = if alarm.label.is_empty() { tr("Alarm") } else { alarm.label.as_str() };
        ui.text(label, inner, 12.5, 400, if alarm.enabled { c.dim } else { c.faint });
    }
}

fn timer(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(10.0, 9.0);
    if let Some(t) = &st.timer {
        let left = t.left().as_secs_f32();
        let ring = a.cut_left(34.0);
        ui.p.ring(ring.cx(), ring.cy(), 13.0, 3.2, left / t.total.max(1) as f32, c.accent, c.track);
        a.cut_left(10.0);
        ui.text(&countdown(left.ceil() as i64), a.cut_left(86.0), 20.0, 600, c.text);
        ui.icon_button(a.cut_right(34.0), g::CLOSE, tr("End"), Act::TimerStop);
        a.cut_right(4.0);
        let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
        ui.icon_button(a.cut_right(34.0), gl, l, Act::TimerPause);
        ui.text(if t.focus { tr("Focus: alerts are quiet") } else { tr("Timer") }, a, 12.5, 400, c.dim);
        return;
    }
    let focus = a.cut_right(118.0);
    let m = st.cfg.home.focus_minutes;
    ui.button(focus, Some(g::FOCUS), &format!("{} {m}", tr("Focus")), Kind::Primary, Act::Focus);
    a.cut_right(8.0);
    for n in [15, 5] {
        ui.button(a.cut_right(if n > 9 { 62.0 } else { 55.0 }), None, &format!("{n} min"), Kind::Normal, Act::Timer(n * 60)).label = format!("{} {n} min", tr("Timer"));
        a.cut_right(6.0);
    }
    ui.spot(a, tr("Set a timer"), 10.0, Act::Field(Field::Timer)).role = Role::Field;
    ui.p.icon(g::TIMER, a.cut_left(20.0), 15.0, c.dim);
    a.cut_left(6.0);
    ui.edit(a, Field::Timer, tr("Timer: 1h 30…"), 13.0);
}

fn rows(st: &State, t: Tab) -> usize {
    match t {
        Tab::Stash => st.stash.items.len(),
        Tab::Todo => st.todos.len(),
        Tab::Notes => st.notes.len(),
    }
}
fn row_height(t: Tab) -> f32 {
    match t {
        Tab::Stash => 46.0,
        Tab::Todo => 36.0,
        Tab::Notes => 62.0,
    }
}
pub fn ago(st: &State, utc: i64) -> String {
    let s = (super::bar::utc(st) - utc).max(0);
    match s {
        0..=59 => tr("now").into(),
        60..=3599 => format!("{} min", s / 60),
        3600..=86399 => format!("{} h", s / 3600),
        _ => smooth_core::i18n::plural((s / 86400) as u64, "day", "days", ["день", "дня", "дней"]),
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = tab(st) else { return };
    let mut a = ui.p.area();
    let h = row_height(t);
    match t {
        Tab::Stash => {
            for i in &st.stash.items {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let title = super::clips::title(i);
                let sub = if matches!(i.kind, StashKind::Code { .. }) { super::clips::about(i) } else { String::new() };
                let s = ui.spot(hit, &format!("{}: {title}", tr("Copy")), 12.0, Act::StashCopy(i.id));
                s.alt = Act::Open(What::Menu(Menu::Stash(i.id)));
                s.take = Some(i.id);
                r.cut_left(6.0);
                super::clips::tile(ui, i, r.cut_left(34.0).center(34.0, 34.0), 9.0);
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Delete"), Act::StashDelete(i.id));
                if i.pinned {
                    ui.p.icon(g::PIN, r.cut_right(20.0), 12.0, c.accent);
                }
                ui.right(&ago(st, i.at), r.cut_right(58.0), 11.5, 400, c.faint);
                r.cut_right(8.0);
                if sub.is_empty() {
                    ui.text(&title, r, 13.0, 400, c.text);
                } else {
                    ui.text(&title, rect(r.x, r.y + 5.0, r.w, 20.0), 14.0, 600, c.text);
                    ui.text(&sub, rect(r.x, r.y + 24.0, r.w, 16.0), 11.5, 400, c.dim);
                }
            }
            if st.stash.items.iter().any(|i| !i.pinned) {
                let [more, clear] = a.center(a.w.min(340.0), 28.0).columns(2, 8.0)[..] else { return };
                ui.button(more, None, tr("Show everything"), Kind::Quiet, Act::Open(What::Clips));
                ui.button(clear, None, tr("Clear everything"), Kind::Quiet, st.stash_clear_act());
            } else {
                ui.button(a.center(170.0, 28.0), None, tr("Show everything"), Kind::Quiet, Act::Open(What::Clips));
            }
        }
        Tab::Todo => {
            for (i, t) in st.todos.iter().enumerate() {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let s = ui.spot(hit, &t.text, 10.0, Act::TodoDone(i));
                s.role = Role::Toggle(t.done);
                r.cut_left(8.0);
                let b = r.cut_left(20.0).center(18.0, 18.0);
                if t.done {
                    ui.p.fill(b, 6.0, c.accent);
                    ui.p.icon(g::CHECK, b, 11.0, c.on_accent);
                } else {
                    ui.p.stroke(b, 6.0, 1.6, c.faint);
                }
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::TodoDelete(i));
                ui.text(&t.text, r, 13.0, 400, if t.done { c.faint } else { c.text });
            }
        }
        Tab::Notes => {
            for n in &st.notes {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                ui.spot(hit, &format!("{}: {}. {}", n.app, n.title, n.body), 12.0, Act::NoteOpen(n.id));
                r.cut_left(8.0);
                ui.sender(n, r.cut_left(34.0).center(32.0, 32.0));
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
                if st.can_reply(n) {
                    let label = tr("Reply");
                    let w = ui.p.measure(label, 13.0, 600).ceil() + 22.0;
                    ui.button(r.cut_right(w).center(w, 28.0), None, label, Kind::Normal, Act::Reply(n.id));
                    r.cut_right(6.0);
                }
                ui.right(&ago(st, n.at), rect(r.right() - 60.0, r.y + 8.0, 56.0, 16.0), 11.5, 400, c.faint);
                ui.text(&n.title, rect(r.x, r.y + 6.0, r.w - 64.0, 20.0), 13.0, 600, c.text);
                let body = if n.body.is_empty() { n.app.clone() } else { n.body.replace('\n', " ") };
                ui.p.text(&body, rect(r.x, r.y + 25.0, r.w, 32.0), smooth_compose::TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: true });
            }
        }
    }
}

fn calendar(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let monday = st.cfg.general.week_starts_monday;
    let today = st.today();
    let mut head = a.cut_top(34.0);
    let step = |n: i64| Act::Day(if st.month { st.day.add_months(n as i32) } else { st.day.add(n * 7) });
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Later"), step(1));
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Earlier"), step(-1));
    if st.day != today {
        ui.button(head.cut_right(68.0).inset(2.0, 3.0), None, tr("Today"), Kind::Normal, Act::Day(today));
    }
    let title = format!("{} {}", month(st.day.m), st.day.y);
    let w = ui.p.measure(&title, 14.0, 600) + 34.0;
    let mut t = head.cut_left(w);
    ui.spot(t.inset(-4.0, 3.0), tr("Whole month"), 9.0, Act::Month).role = Role::Toggle(st.month);
    ui.p.icon(g::DOWN, t.cut_right(20.0), 10.0, c.dim);
    ui.text(&title, t, 14.0, 600, c.text);

    let first = if st.month { smooth_core::date::Date::new(st.day.y, st.day.m, 1) } else { st.day }.week_start(monday);
    let names = a.cut_top(22.0).columns(7, 4.0);
    for (i, r) in names.into_iter().enumerate() {
        ui.center(weekday_short(first.add(i as i64).weekday()).trim_end_matches('.'), r, 11.5, 400, c.faint);
    }
    for week in 0..weeks(st) {
        for (i, r) in a.cut_top(40.0).inset(0.0, 1.0).columns(7, 4.0).into_iter().enumerate() {
            let d = first.add((week * 7 + i) as i64);
            let on = d == st.day;
            let q = r.center(36.0, 36.0);
            if on {
                ui.p.fill(q, 12.0, c.accent);
            } else if d == today {
                ui.p.stroke(q, 12.0, 1.5, c.accent);
            }
            let col = if on {
                c.on_accent
            } else if st.month && d.m != st.day.m {
                c.faint
            } else {
                c.text
            };
            ui.center(&d.d.to_string(), rect(q.x, q.y - 1.0, q.w, q.h - 4.0), 13.5, 600, col);
            for k in 0..st.agenda(d).len().min(3) {
                let n = st.agenda(d).len().min(3) as f32;
                ui.p.circle(q.cx() + (k as f32 - (n - 1.0) / 2.0) * 5.0, q.bottom() - 6.5, 1.7, if on { c.on_accent } else { c.accent });
            }
            ui.spot(q, &long_date(d), 12.0, Act::Day(d)).role = Role::Radio(on);
        }
    }
    a.cut_top(8.0);
    let list = st.agenda(st.day);
    if list.is_empty() {
        ui.text(tr("Nothing planned"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.dim);
    }
    for (i, (start, end, title, place, own)) in list.iter().take(4).enumerate() {
        let mut r = a.cut_top(40.0).inset(0.0, 2.0);
        ui.p.fill(r, 11.0, c.card);
        let all_day = own.and_then(|i| st.own[i].all_day).unwrap_or_else(|| end - start >= 86400 || minutes(*start) == 0 && (own.is_some() || end > start && minutes(*end) == 0));
        let past = if all_day { st.day < today } else { *end.max(start) < st.now };
        ui.p.fill(rect(r.x + 7.0, r.y + 8.0, 3.0, r.h - 16.0), 1.5, if past { c.faint } else { c.accent });
        r.cut_left(18.0);
        let when = if all_day { tr("All day").to_string() } else { clock(minutes(*start), st.h24()) };
        ui.text(&when, r.cut_left(62.0), 12.5, 600, c.dim);
        if let Some(k) = own {
            ui.icon_button(r.cut_right(32.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::EventDelete(*k));
        }
        if i == 3 && list.len() > 4 {
            ui.right(&format!("+{}", list.len() - 4), r.cut_right(34.0).inset(6.0, 0.0), 12.0, 600, c.dim);
        }
        let w = ui.p.measure(title, 13.0, 400).min(r.w);
        ui.text(title, r, 13.0, 400, if past { c.dim } else { c.text });
        if !place.is_empty() && r.w - w > 60.0 {
            ui.text(place, rect(r.x + w + 10.0, r.y, r.w - w - 18.0, r.h), 12.0, 400, c.faint);
        }
    }
    a.cut_top(8.0);
    let hint = if st.day == today { tr("Add to today: lunch 13:00") } else { tr("Add to this day: lunch 13:00") };
    ui.field(a.cut_top(40.0), Field::Agenda, hint, Some(g::ADD), 13.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn paint_home(gfx: &smooth_compose::Gfx, st: &State) -> (Out, Out) {
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0, zoom: 1.0 };
        let (w, h) = size(st, ctx);
        let mut out = Out::default();
        let mut body_out = Out::default();
        let _ = gfx.offscreen(w as u32, h as u32, 1.0, |p| {
            let mut ui = Ui::new(p, st, ctx);
            draw(&mut ui);
            out = ui.out;
            if let Some((r, bh)) = out.body {
                p.inner(rect(r.x, r.y, r.w, bh), |p| {
                    let mut ui = Ui::new(p, st, ctx);
                    body(&mut ui);
                    body_out = ui.out;
                });
            }
        }).unwrap();
        (out, body_out)
    }

    #[test]
    fn what_is_below_the_clocks_moves_as_one() {
        use crate::views::seam;
        let mut st = State::new(Default::default(), smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: true, accent: None });
        st.clock_tool = ClockTool::Stopwatch;
        let before = stack(&st);
        st.clock_tool = ClockTool::Alarm;
        let after = stack(&st);
        assert!(after.1 > before.1);
        // The tabs are the first that move, and all below them moves by as much.
        let tabs = |s: &(Vec<(u8, f32)>, f32)| s.0.iter().find(|p| p.0 == 3).unwrap().1;
        assert_eq!(seam(&before.0, &after.0), Some((tabs(&before), tabs(&after))));
        assert_eq!(seam(&after.0, &before.0), Some((tabs(&after), tabs(&before))));
        // Only the end changes: a longer calendar is just uncovered.
        assert_eq!(seam(&after.0, &after.0), None);
        // Something appears above: all the rest makes room for it.
        assert_eq!(seam(&before.0[1..], &before.0), None);
        let lower: Vec<_> = before.0.iter().map(|p| (p.0, p.1 + 126.0)).collect();
        assert_eq!(seam(&before.0, &lower), Some((before.0[0].1, lower[0].1)));
        assert_eq!(seam(&[], &before.0), None);
    }

    fn sample_note(id: u32) -> smooth_platform::notify::Note {
        smooth_platform::notify::Note {
            id,
            app: "Mail".into(),
            aumid: String::new(),
            program: String::new(),
            title: "Hello".into(),
            body: "Message body".into(),
            at: 0,
            face: None,
            link: None,
            reply: None,
        }
    }

    #[test]
    fn notes_clear_button_is_above_list_once_and_hidden_when_empty_or_replying() {
        use windows::Win32::System::WinRT::*;
        let _ = unsafe { RoInitialize(RO_INIT_SINGLETHREADED) };
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })
        };
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: true, accent: None };
        let gfx = smooth_compose::Gfx::new().unwrap();
        let mut st = State::new(Default::default(), look);
        st.tab = Tab::Notes;
        st.notes = vec![sample_note(1), sample_note(2)];

        let is_ask = |s: &crate::ui::Spot| matches!(s.act, Act::Open(What::Menu(Menu::NotesClear)));
        let is_clear = |s: &crate::ui::Spot| matches!(s.act, Act::NotesClear) || is_ask(s);

        let (out, body_out) = paint_home(&gfx, &st);
        let clear_chrome: Vec<_> = out.spots.iter().filter(|s| is_ask(s)).collect();
        assert_eq!(clear_chrome.len(), 1, "clear button should ask before clearing by default");
        assert!(out.spots.iter().all(|s| !matches!(s.act, Act::NotesClear)));
        assert!(body_out.spots.iter().all(|s| !is_clear(s)), "clear button must not be in scrolled body");
        let (list_r, body_h) = out.body.expect("notes list body should exist");
        assert_eq!(body_h, st.notes.len() as f32 * row_height(Tab::Notes));
        assert!(clear_chrome[0].r.bottom() <= list_r.y, "clear button must sit above the scrolled list");

        // Turning off the confirmation toggle switches the button to clear directly.
        st.cfg.confirm.notes_clear = false;
        let (out_direct, body_direct) = paint_home(&gfx, &st);
        assert_eq!(out_direct.spots.iter().filter(|s| matches!(s.act, Act::NotesClear)).count(), 1);
        assert!(out_direct.spots.iter().all(|s| !is_ask(s)));
        assert!(body_direct.spots.iter().all(|s| !is_clear(s)));
        st.cfg.confirm.notes_clear = true;

        // With the Sent banner shown, the clear button sits below it and still above the list.
        let normal_y = clear_chrome[0].r.y;
        st.sent_until = Some(Instant::now() + Duration::from_secs(2));
        let (out_sent, body_sent) = paint_home(&gfx, &st);
        let clear_sent: Vec<_> = out_sent.spots.iter().filter(|s| is_ask(s)).collect();
        assert_eq!(clear_sent.len(), 1);
        assert!(body_sent.spots.iter().all(|s| !is_clear(s)));
        assert!(clear_sent[0].r.y > normal_y, "clear button should sit below the Sent banner");
        assert!(clear_sent[0].r.bottom() <= out_sent.body.unwrap().0.y);
        st.sent_until = None;

        // While replying, the clear button is hidden.
        st.replying = Some(Replying { note: st.notes[0].clone(), stage: ReplyStage::Editing, where_: ReplyWhere::Home });
        let (out_reply, body_reply) = paint_home(&gfx, &st);
        assert!(out_reply.spots.iter().all(|s| !is_clear(s)));
        assert!(body_reply.spots.iter().all(|s| !is_clear(s)));
        assert!(out_reply.body.is_none());
        st.replying = None;

        // With no notifications, the clear button is hidden.
        st.notes.clear();
        let (out_empty, body_empty) = paint_home(&gfx, &st);
        assert!(out_empty.spots.iter().all(|s| !is_clear(s)));
        assert!(body_empty.spots.iter().all(|s| !is_clear(s)));
        assert!(out_empty.body.is_none());
    }
}
