//! The bar: the islands and the pill at rest.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::Align;
use smooth_core::agents::Phase;
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::{Ai, Count, Detail, DiskShows, GpuShows, Island, Music};
use smooth_core::date::{countdown, minutes, span, Date};
use smooth_core::feeds::Sky;
use smooth_core::i18n::{plural, tr, weekday_short};
use smooth_core::{rect, Rect};

pub const H: f32 = 40.0;
pub const PILL_H: f32 = H;
pub const SLOT: f32 = 42.0;
/// The sprite of the mark, among those of the apps.
const START: &str = "start:";
/// The picture of a screenshot in the pill.
const SHOT_H: f32 = 34.0;
const SHOT_GAP: f32 = 6.0;
/// How tall it is at least in a bar at the side.
const SHOT_TALL: f32 = 50.0;
/// The cover in full media view, and the minimum size of a spinning record disc.
const MEDIA_ART: f32 = 30.0;
const SIDE_MEDIA_ART: f32 = 32.0;
pub const SHOT_ROUND: f32 = 10.0;
pub const CODE_SIZE: (f32, f32) = (400.0, 196.0);
pub const APP_VOLUME_SIZE: (f32, f32) = (264.0, 62.0);
/// Diameter of the accent dot signalling unseen notifications.
const UNSEEN_DOT: f32 = 6.0;
const UNSEEN_KEY: &str = "unseen";

pub fn unseen_text(n: usize) -> String {
    plural(n as u64, "new notification", "new notifications", ["новое уведомление", "новых уведомления", "новых уведомлений"])
}

/// The size of the only picture on the small island of music, if that is what it shows.
fn small_art(st: &State, column: bool) -> Option<f32> {
    if !st.small() || st.track.is_none() || st.pill() != Pill::Media || st.cfg.bar.music == Music::Dots {
        return None;
    }
    let icon = st.cfg.bar.icon_size;
    Some(if st.cfg.bar.music_record { icon.max(if column { SIDE_MEDIA_ART } else { MEDIA_ART }) } else { icon })
}
/// Where the dot lies on that picture: on its edge at the top right, round or not.
fn dot_on_art(area: Rect, size: f32, round: bool) -> Rect {
    let out = size / 2.0 * if round { std::f32::consts::FRAC_1_SQRT_2 } else { 0.80 };
    let d = UNSEEN_DOT + SIGN_LINE * 2.0;
    rect(area.cx() + out - d / 2.0, area.cy() - out - d / 2.0, d, d)
}

/// Position of the unseen-notification dot inside its island, clear of rounded corners and content.
fn unseen_dot_rect(area: Rect, i: Island, pill: &Pill, column: bool) -> Rect {
    let r = (area.w.min(area.h) / 2.0).min(24.0);
    // Keep the 6px dot comfortably inside the full-round (round = 1.0) corner arc.
    let inset = (r - (r - 5.2).max(0.0) / std::f32::consts::SQRT_2).round().max(7.0);
    let (cx, cy) = if i == Island::Status && column {
        // In a vertical status column the clock sits at the bottom.
        (area.cx(), area.bottom() - 5.5)
    } else if i == Island::Pill && !column && *pill == Pill::Alarm {
        // The Stop button at the right end of a ringing alarm is accent-filled; place the dot on the left.
        (area.x + inset, area.y + inset)
    } else {
        (area.right() - inset, area.y + inset)
    };
    rect(cx - UNSEEN_DOT / 2.0, cy - UNSEEN_DOT / 2.0, UNSEEN_DOT, UNSEEN_DOT)
}

/// Lays things out along an island. Without a painter it only measures.
struct Flow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    c: Palette,
    x: f32,
    h: f32,
    column: bool,
}
impl<'a, 'p> Flow<'_, 'a, 'p> {
    fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = if self.column { rect(0.0, self.x, self.h, w) } else { rect(self.x, 0.0, w, self.h) };
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    fn gap(&mut self, w: f32) {
        self.x += w;
    }
    fn caption(&mut self, s: &str, size: f32, col: Color) {
        self.add(17.0, |ui, r| {
            let width = ui.p.measure(s, size, 600);
            // Clear of the round ends of the island.
            let scale = ((r.w - 8.0) / width.max(1.0)).clamp(0.78, 1.0);
            ui.center(s, r.inset(1.0, 0.0), size * scale, 600, col);
        });
    }
    /// What is too wide for one line of a column, on two: `25.8` and `GB`.
    fn amount(&mut self, s: &str, col: Color, unit: Color) {
        let (n, rest) = s.split_once(' ').unwrap_or((s, ""));
        self.caption(n, 11.5, col);
        if !rest.is_empty() {
            self.gap(-3.0);
            self.add(14.0, |ui, r| ui.center(rest, r, 10.0, 600, unit));
        }
    }
    fn text(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, s, size, weight, col);
    }
    /// Text in the space `like` would take, so that the island does not twitch with every digit.
    fn sized(&mut self, s: &str, like: &str, size: f32, weight: u16, col: Color) {
        let w = self.sh.measure(s, size, weight, None).0.max(self.sh.measure(like, size, weight, None).0).ceil() + 1.0;
        self.add(w, |ui, r| ui.text(s, r, size, weight, col));
    }
    fn icon(&mut self, glyph: char, size: f32, col: Color) {
        self.add(size + 2.0, |ui, r| ui.p.icon(glyph, r, size, col));
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    let _scr = st.on_screen(ctx.monitor);
    let h = if i == Island::Pill { pill_height(st) } else { H };
    let mut f = Flow { ui: None, sh, c: st.pal_for(ctx.monitor, &What::Island(i)), x: 0.0, h, column: column_on(st, ctx.monitor, i) };
    island(&mut f, st, ctx, i);
    if f.column { (h, f.x.ceil()) } else { (f.x.ceil(), h) }
}
pub fn pill_height(st: &State) -> f32 {
    match st.pill() {
        Pill::Toast => 62.0,
        Pill::Reply => match st.replying.as_ref().map(|r| r.stage) {
            Some(ReplyStage::Sent(_)) => PILL_H,
            _ => 62.0,
        },
        // Small, it is an island like the others.
        _ if st.small() => H,
        _ => PILL_H,
    }
}
pub fn draw(ui: &mut Ui, i: Island) {
    let (st, ctx, c, area) = (ui.st, ui.ctx, ui.c, ui.p.area());
    let _scr = st.on_screen(ctx.monitor);
    let column = column_on(st, ctx.monitor, i);
    let h = if column { area.w } else { area.h };
    let sh = ui.p.shared();
    if let Some(whole) = whole(st, i) {
        let a = ui.p.area();
        let s = ui.spot(a, &whole.0, a.h / 2.0, whole.1);
        s.alt = Act::Open(What::Menu(if i == Island::Notes { Menu::NotesBar } else { Menu::Bar }));
        s.detail = detail(st, i);
        s.take = st.shot.map(|s| s.id).filter(|_| i == Island::Pill && st.pill() == Pill::Shot);
        // Without words on it, it says them when pointed at.
        s.tip = match i {
            Island::Ai if st.cfg.ai.detail == Detail::Rings => Some(s.detail.clone()),
            Island::Language => Some(s.detail.clone()),
            Island::Notes | Island::Desktop => Some(whole.0.clone()),
            Island::Folder => Some(if column { whole.0.clone() } else { st.bar_folder_root() }),
            Island::Pill if column => Some(match st.pill() {
                Pill::Idle => greeting(st),
                Pill::Next(n) => st.events[n].title.clone(),
                Pill::Agents => st.busy_agents().first().map_or_else(|| whole.0.clone(), |a| format!("{} · {}", a.title, doing(a.phase))),
                _ => whole.0.clone(),
            }),
            Island::Pill if st.small() => Some(whole.0.clone()),
            _ if column && !s.detail.is_empty() => Some(s.detail.clone()),
            _ => None,
        };
        if i == Island::Pill && st.unseen_island() == Some(Island::Pill) {
            let says = unseen_text(st.unseen_notes());
            s.tip = Some(match s.tip.take() {
                Some(t) => format!("{t} · {says}"),
                None => says,
            });
        }
    }
    island(&mut Flow { ui: Some(ui), sh, c, x: 0.0, h, column }, st, ctx, i);
    if st.unseen_island() == Some(i) {
        let (r, draw) = match small_art(st, column).filter(|_| i == Island::Pill) {
            Some(size) => (dot_on_art(area, size, st.cfg.bar.music_record), Drawn::Sign(c.accent, c.solid)),
            None => (unseen_dot_rect(area, i, &st.pill(), column), Drawn::Dot(c.accent)),
        };
        ui.out.sprites.push(Sprite { key: UNSEEN_KEY.into(), r, draw, magnify: false });
    }
    // Islands are round, so what lights up inside them is round too.
    for s in &mut ui.out.spots {
        s.glow = s.glow.map(|_| (if column { s.r.w.min(s.r.h) } else { s.r.h } / 2.0).min(24.0));
    }
}

/// What an island says, in words.
fn detail(st: &State, i: Island) -> String {
    let s = &st.stats;
    match i {
        Island::Memory if s.mem_total > 0 => format!("{}, {}", percent(s.mem_used as f32 / s.mem_total as f32), bytes(s.mem_used)),
        Island::Cpu => percent(s.cpu),
        Island::Gpu => gpu_detail(st.gpu.as_ref()),
        Island::Disk => s.disks.first().map_or(String::new(), |d| match st.cfg.bar.disk {
            DiskShows::Free => format!("{}: {} {}", d.letter, bytes(d.free), tr("free")),
            DiskShows::Activity => format!("{}: {} {}", d.letter, percent(d.busy), tr("active")),
        }),
        Island::Network => format!("{} {}, {} {}", tr("Download"), speed(s.down), tr("Upload"), speed(s.up)),
        Island::Ai => {
            let all: Vec<_> = on_bar(st).map(|(p, w)| format!("{} {}", p.name, percent(st.cfg.ai.shown(w.used / 100.0)))).collect();
            let what = if st.cfg.ai.count == Count::Left && !all.is_empty() { format!("{} ", tr("Left:")) } else { String::new() };
            what + &all.join(", ")
        }
        Island::ScreenTime => span(st.screen.total(Date::of(st.now))),
        Island::Language => st.typing_in().map_or(String::new(), |l| l.name.clone()),
        Island::Sound => super::quick::volume_says(st),
        Island::Pill if st.unseen_island() == Some(Island::Pill) => unseen_text(st.unseen_notes()),
        _ => String::new(),
    }
}

/// Islands that are one big button: what they are called and what they open.
fn whole(st: &State, i: Island) -> Option<(String, Act)> {
    let w = |s: &'static str| Some((tr(s).to_string(), Act::Toggle(What::Widget(i))));
    match i {
        Island::Pill => match st.pill() {
            Pill::Reply => match st.replying.as_ref().map(|r| r.stage) {
                Some(ReplyStage::Sent(_)) => Some((tr("Sent").to_string(), Act::CancelReply)),
                _ => None,
            },
            Pill::Alarm => {
                let r = st.ringing.as_ref()?;
                let time = st.clock(r.hour as i64 * 60 + r.minute as i64);
                let title = if r.label.is_empty() { format!("{} {time}", tr("Alarm")) } else { format!("{time} · {}", r.label) };
                Some((title, Act::Toggle(What::Home)))
            }
            Pill::Toast => {
                let t = st.toast.as_ref()?;
                Some((
                    format!("{}: {}. {}", t.note.app, t.note.title, t.note.body),
                    match &t.to {
                        To::Event(day, _) => Act::EventDay(*day),
                        To::Memo(id) => Act::Memo(crate::notes::Action::Open(*id)),
                        To::Sender => Act::NoteOpen(t.note.id),
                        To::Thread(id) => Act::Agent(id.clone()),
                        To::Update => Act::Open(What::Update),
                        To::Devices(_) => Act::Open(What::Quick(Quick::Main)),
                    },
                ))
            }
            Pill::Agents => Some(match st.busy_agents()[..] {
                [a] => (format!("{}: {}", a.title, doing(a.phase)), Act::Agent(a.id.clone())),
                _ => ("T3 Code".into(), st.t3().map_or(Act::Toggle(What::Home), |a| Act::App(a.id.clone()))),
            }),
            Pill::Shot => Some((tr("Screenshot").into(), Act::Open(What::Shot))),
            Pill::Code => Some((format!("{}: {}", tr("Copy"), st.code.as_ref()?.digits), Act::CopyCode)),
            Pill::Stopwatch => Some((format!("{} {}", tr("Stopwatch"), smooth_core::alarms::format_stopwatch(st.stopwatch.secs())), Act::Toggle(What::Home))),
            Pill::Media => Some((st.track.as_ref().map(|t| format!("{} – {}", t.title, t.artist))?, Act::Toggle(What::Home))),
            _ => Some((tr("Home").to_string(), Act::Toggle(What::Home))),
        },
        Island::Language => st.typing_in().map(|_| (tr("Keyboard language").to_string(), Act::NextLanguage)),
        Island::Notes => Some((tr("Notes").into(), Act::Toggle(What::Notes))),
        Island::Desktop => Some((if st.desktop.is_empty() { tr("Show desktop") } else { tr("Restore windows") }.to_string(), Act::ShowDesktop)),
        Island::Folder => Some((st.bar_folder_name(), Act::Toggle(What::Widget(Island::Folder)))),
        Island::Sound => w("Volume mixer"),
        Island::Memory => w("Memory"),
        Island::Cpu => w("Processor"),
        Island::Gpu => w("Graphics card"),
        Island::Disk => w("Disks"),
        Island::Network => w("Network"),
        Island::Ai => w("AI limits"),
        Island::Github => w("GitHub"),
        Island::ScreenTime => w("Screen time"),
        Island::Wallpaper => w("Wallpaper"),
        Island::Status | Island::Apps | Island::Tray | Island::Discord => None,
    }
}

/// The AI accounts on the bar, each with the limit that stands for it.
fn on_bar(st: &State) -> impl Iterator<Item = (&smooth_core::usage::Plan, smooth_core::usage::Window)> {
    let seats = smooth_core::usage::seats(&st.cfg.ai, &st.accounts);
    st.accounts.iter().zip(seats).filter(|x| x.1 == smooth_core::config::Seat::Bar).filter_map(|(p, _)| Some((p, p.main(st.cfg.ai.number, utc(st))?)))
}

pub fn percent(v: f32) -> String {
    format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as u32)
}

/// Temperature threshold (°C) at or above which GPU indicators highlight with `warn`.
pub const GPU_HOT: f32 = 85.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuBarText {
    pub load: Option<String>,
    pub heat: Option<String>,
    pub hot: bool,
}

pub fn gpu_heat(t: f32) -> String {
    format!("{}°C", t.round() as i32)
}

/// `2,8 из 8,0 GB` / `2.8 of 8.0 GB`, using one unit taken from `total`.
pub fn gpu_memory_text(used: u64, total: u64) -> String {
    if total == 0 {
        return bytes(used);
    }
    let (div, unit) = match total as f64 {
        n if n >= 1e12 => (1099511627776.0, "TB"),
        n if n >= 1e9 => (1073741824.0, "GB"),
        n if n >= 1e6 => (1048576.0, "MB"),
        _ => (1024.0, "KB"),
    };
    let fmt = |n: u64| {
        let v = n as f64 / div;
        let s = if v >= 100.0 || unit == "KB" { format!("{v:.0}") } else { format!("{v:.1}") };
        if smooth_core::i18n::russian() { s.replace('.', ",") } else { s }
    };
    format!("{} {} {} {unit}", fmt(used), tr("of"), fmt(total))
}

pub fn gpu_bar_text(mode: GpuShows, gpu: Option<&smooth_platform::gpu::Gpu>) -> GpuBarText {
    let Some(g) = gpu else {
        return GpuBarText { load: Some("—".into()), heat: None, hot: false };
    };
    let heat = g.heat.filter(|t| t.is_finite());
    let hot = heat.is_some_and(|t| t >= GPU_HOT);
    let pct = percent(g.load);
    match (mode, heat) {
        (GpuShows::Load, _) => GpuBarText { load: Some(pct), heat: None, hot },
        (GpuShows::Heat, Some(t)) => GpuBarText { load: None, heat: Some(gpu_heat(t)), hot },
        (GpuShows::Heat, None) => GpuBarText { load: Some(pct), heat: None, hot: false },
        (GpuShows::Both, Some(t)) => GpuBarText { load: Some(pct), heat: Some(gpu_heat(t)), hot },
        (GpuShows::Both, None) => GpuBarText { load: Some(pct), heat: None, hot: false },
    }
}

pub fn gpu_detail(gpu: Option<&smooth_platform::gpu::Gpu>) -> String {
    let Some(g) = gpu else { return tr("No graphics card").into() };
    let mut parts = vec![percent(g.load)];
    if g.total > 0 {
        parts.push(gpu_memory_text(g.used, g.total));
    }
    if let Some(t) = g.heat.filter(|t| t.is_finite()) {
        parts.push(gpu_heat(t));
    }
    parts.join(" · ")
}
pub fn load_color(c: &Palette, v: f32) -> Color {
    if v > 0.90 {
        c.bad
    } else if v >= 0.75 {
        if c.dark { c.warn } else { rgb(0xc5a600) }
    } else {
        c.good
    }
}
/// Always use the consumed fraction, even when the displayed number is the remainder.
pub fn limit_color(used: f32) -> Color {
    match (used.clamp(0.0, 1.0) * 100.0).round() as u32 {
        80.. => rgb(0xf87171),
        60.. => rgb(0xfbbf24),
        _ => rgb(0xc9c3c0),
    }
}

pub fn limit_back(ui: &Ui, r: Rect, radius: f32) {
    if !ui.c.dark {
        ui.p.fill(r, radius, rgb(0x302d35));
    }
}

pub fn load_track(c: &Palette, v: f32) -> Color {
    if v >= 0.595 { limit_color(v).alpha(0.34) } else { c.track }
}

/// Brand colour on the bar's AI ring so each provider is recognisable at a glance without red/yellow overrides.
pub fn ai_ring_color(p: &smooth_core::usage::Plan, used: f32) -> Color {
    let matches = |needle: &str| {
        [p.maker.as_str(), p.name.as_str(), p.id.as_str()]
            .into_iter()
            .any(|s| s.to_ascii_lowercase().contains(needle))
    };
    if matches("claude") || matches("anthropic") {
        // Official Anthropic Claude terracotta orange.
        rgb(0xd97757)
    } else if matches("codex") || matches("openai") {
        Color::WHITE
    } else {
        limit_color(used)
    }
}

fn ai_ring_track(p: &smooth_core::usage::Plan, c: &Palette, used: f32) -> Color {
    let col = ai_ring_color(p, used);
    if col == Color::WHITE {
        Color::WHITE.alpha(0.24)
    } else if col == rgb(0xd97757) {
        col.alpha(0.30)
    } else {
        load_track(c, used)
    }
}

#[test]
fn limit_colours_follow_consumption() {
    assert_eq!(limit_color(0.04), limit_color(0.41));
    assert_eq!(limit_color(0.74), rgb(0xfbbf24));
    for v in [0.8, 0.84, 0.93, 1.0] {
        assert_eq!(limit_color(v), rgb(0xf87171));
    }
}

#[test]
fn ai_ring_uses_provider_brand_colours() {
    let claude = smooth_core::usage::Plan { id: "claude".into(), name: "Claude".into(), maker: "Claude".into(), ..Default::default() };
    let codex = smooth_core::usage::Plan { id: "codex".into(), name: "Codex".into(), maker: "Codex".into(), ..Default::default() };
    let other = smooth_core::usage::Plan { id: "other".into(), name: "Other".into(), maker: "Other".into(), ..Default::default() };
    for used in [0.05, 0.65, 0.95, 1.0] {
        assert_eq!(ai_ring_color(&claude, used), rgb(0xd97757));
        assert_eq!(ai_ring_color(&codex, used), Color::WHITE);
    }
    assert_eq!(ai_ring_color(&other, 0.95), rgb(0xf87171));
}
/// How far a limit is used, in words.
pub fn limit(ai: &Ai, used: f32) -> String {
    let p = percent(ai.shown(used / 100.0));
    match ai.count {
        Count::Left => tr("{} left").replace("{}", &p),
        Count::Used => p,
    }
}
pub fn speed(v: f64) -> String {
    format!("{}/s", bytes(v as u64))
}

fn gauge(f: &mut Flow, v: f32, glyph: char) {
    let c = f.c;
    f.add(24.0, |ui, r| {
        ui.p.ring(r.cx(), r.cy(), 11.0, 2.4, v, load_color(&c, v), c.track);
        ui.p.icon(glyph, r, 10.0, c.dim);
    });
}

pub fn sky_glyph(s: Sky, day: bool) -> &'static str {
    match s {
        Sky::Clear if day => "☀️",
        Sky::Clear => "🌙",
        Sky::Partly if day => "⛅",
        Sky::Partly | Sky::Cloudy => "☁️",
        Sky::Fog => "🌫️",
        Sky::Rain => "🌧️",
        Sky::Snow => "🌨️",
        Sky::Storm => "⛈️",
    }
}
pub fn degrees(st: &State, t: f32) -> String {
    let t = if st.cfg.weather.units == smooth_core::config::Units::Fahrenheit { t * 1.8 + 32.0 } else { t };
    format!("{}°", t.round() as i32)
}
pub fn net_glyph(st: &State) -> char {
    let n = &st.net;
    if n.name.is_empty() {
        g::OFFLINE
    } else if n.wireless {
        g::WIFI[n.bars.min(4) as usize]
    } else {
        g::ETHERNET
    }
}
pub fn volume_glyph(st: &State) -> char {
    let s = &st.sound;
    match (s.volume * 100.0) as u32 {
        _ if s.muted => g::MUTE,
        0 => g::VOLUME[0],
        1..=33 => g::VOLUME[1],
        34..=66 => g::VOLUME[2],
        _ => g::VOLUME[3],
    }
}
pub fn battery_glyph(b: &smooth_platform::power::Battery) -> char {
    let i = (b.percent as usize + 5) / 10;
    if b.plugged {
        g::CHARGING[i.min(10)]
    } else {
        g::BATTERY[i.min(10)]
    }
}

fn pinned_tray(st: &State) -> impl Iterator<Item = usize> + '_ {
    st.cfg.bar.tray_pins.iter().filter_map(|key| st.tray.iter().position(|t| t.available() && t.pin_key == *key))
}

fn tray(f: &mut Flow, st: &State, ctx: Ctx) {
    let pins: Vec<_> = pinned_tray(st).collect();
    if pins.is_empty() {
        return;
    }
    let slots = ((st.edge_on(ctx.monitor).along(ctx.w, ctx.h) * 0.18 / 32.0) as usize).max(2);
    let visible = if pins.len() > slots { slots - 1 } else { pins.len() };
    f.gap(5.0);
    for &i in &pins[..visible] {
        f.add(32.0, |ui, r| super::quick::tray_icon(ui, i, r.center(32.0, 32.0)));
    }
    if visible < pins.len() {
        f.add(36.0, |ui, r| {
            let q = r.center(36.0, 32.0);
            ui.center(&format!("+{}", pins.len() - visible), q, 12.0, 600, ui.c.dim);
            ui.spot(q, tr("In the background"), 11.0, Act::Open(What::Quick(Quick::Main)));
        });
    }
    f.gap(5.0);
}

/// Alerts keep their room for text and controls, opening towards the screen.
fn column(st: &State, i: Island) -> bool {
    column_on(st, st.cur_monitor(), i)
}
fn column_on(st: &State, monitor: isize, i: Island) -> bool {
    let _scr = st.on_screen(monitor);
    st.edge_on(monitor).vertical() && !(i == Island::Pill && matches!(st.pill(), Pill::Toast | Pill::Reply | Pill::Code | Pill::Volume | Pill::Alarm))
}

pub fn download_tip(st: &State) -> String {
    let count = plural(st.transfers.len() as u64, "download", "downloads", ["загрузка", "загрузки", "загрузок"]);
    let progress = smooth_platform::downloads::progress(&st.transfers).map(percent).unwrap_or_else(|| {
        bytes(st.transfers.iter().fold(0u64, |sum, d| sum.saturating_add(d.received)))
    });
    format!("{count} · {progress}")
}

fn download_ring(f: &mut Flow, st: &State) {
    if !st.cfg.bar.show_downloads || st.transfers.is_empty() {
        return;
    }
    let column = f.column;
    f.add(34.0, |ui, r| {
        let value = smooth_platform::downloads::progress(&st.transfers).unwrap_or(0.0);
        ui.p.ring(r.cx(), r.cy(), 11.0, 2.4, value, ui.c.accent, ui.c.track);
        ui.p.icon(g::DOWNLOAD, r, 12.0, ui.c.text);
        let hit = if column { r.inset(2.0, 0.0) } else { r.inset(0.0, 4.0) };
        let s = ui.spot(hit, tr("Downloads"), 16.0, Act::Toggle(What::Downloads));
        s.alt = Act::Open(What::Menu(Menu::Bar));
        s.detail = download_tip(st);
        s.tip = Some(s.detail.clone());
    });
}

/// Rows in a vertical island stay upright, including the hit targets.
fn side_status(f: &mut Flow, st: &State) {
    let c = f.c;
    let day = Date::of(st.now);
    let time = st.clock(minutes(st.now));
    let button = |ui: &mut Ui, r: Rect, label: &str, detail: String, what| {
        let s = ui.spot(r.inset(2.0, 0.0), label, 16.0, Act::Toggle(what));
        s.alt = Act::Open(What::Menu(Menu::Bar));
        s.tip = Some(detail.clone());
        s.detail = detail;
    };
    f.gap(5.0);
    download_ring(f, st);
    if let Some(w) = &st.weather {
        f.add(39.0, |ui, mut r| {
            let temp = degrees(st, w.temp);
            button(ui, r, tr("Weather"), temp.clone(), What::Weather);
            ui.center(sky_glyph(w.sky, w.day), r.cut_top(21.0), 15.0, 400, c.text);
            ui.center(&temp, r, 12.0, 600, c.text);
        });
    }
    let mic = !st.in_use.microphone.is_empty();
    let camera = !st.in_use.camera.is_empty();
    let sound = !st.cfg.bar.shows(Island::Sound);
    let h = 30.0 + if mic || camera { 19.0 } else { 0.0 } + if st.battery.is_some() { 34.0 } else { 0.0 };
    f.add(h, |ui, mut r| {
        let now = format!("{}, {}", if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name }, percent(st.sound.volume));
        button(ui, r, tr("Quick settings"), now, What::Quick(Quick::Main));
        if mic || camera {
            let a = r.cut_top(19.0);
            if mic {
                ui.p.icon(g::MIC, a.offset(if camera { -8.0 } else { 0.0 }, 0.0), 12.0, c.warn);
            }
            if camera {
                ui.p.icon(g::CAMERA, a.offset(if mic { 8.0 } else { 0.0 }, 0.0), 12.0, c.good);
            }
        }
        let a = r.cut_top(30.0);
        ui.p.icon(net_glyph(st), a.offset(if sound { -8.0 } else { 0.0 }, 0.0), if sound { 13.0 } else { 16.0 }, if st.net.online { c.text } else { c.dim });
        if sound {
            ui.p.icon(volume_glyph(st), a.offset(8.0, 0.0), 13.0, if st.sound.muted { c.dim } else { c.text });
        }
        if let Some(b) = &st.battery {
            ui.p.icon(battery_glyph(b), r.cut_top(16.0), 16.0, if b.percent <= 10 && !b.plugged { c.bad } else { c.text });
            ui.center(&format!("{}%", b.percent), r, 11.0, 400, c.dim);
        }
    });
    let (clock, suffix) = time.split_once(' ').unwrap_or((&time, ""));
    f.add(if suffix.is_empty() { 37.0 } else { 50.0 }, |ui, mut r| {
        let mut clock_detail = format!("{}, {time}", smooth_core::i18n::long_date(day));
        if st.unseen_island() == Some(Island::Status) {
            clock_detail = format!("{clock_detail} · {}", unseen_text(st.unseen_notes()));
        }
        button(ui, r, tr("Home"), clock_detail, What::Home);
        ui.center(&format!("{} {}", weekday_short(day.weekday()), day.d), r.cut_top(17.0), 10.5, 400, c.dim);
        ui.center(clock, r.cut_top(18.0), 12.0, 600, c.text);
        if !suffix.is_empty() {
            ui.center(suffix, r, 10.0, 400, c.dim);
        }
    });
    f.gap(7.0);
}

fn side_pill(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    if st.small() {
        return pill(f, st, ctx);
    }
    match st.pill() {
        Pill::Media => {
            let Some(t) = &st.track else { return };
            f.gap(8.0);
            f.add(SIDE_MEDIA_ART, |ui, r| {
                let b = r.center(SIDE_MEDIA_ART, SIDE_MEDIA_ART);
                match &st.cover {
                    Some(k) if st.cfg.bar.music_record => ui.out.record = Some((b, RecordArt::Cover(k.1.clone()))),
                    Some(k) => ui.p.image(&k.1, b, 10.0, 1.0),
                    None if st.cfg.bar.music_record => ui.out.record = Some((b, RecordArt::Note)),
                    None => ui.tile(&t.app, b),
                }
            });
            f.gap(3.0);
            f.add(17.0, |ui, r| {
                let b = r.inset(4.0, 0.0);
                if ui.p.measure(&t.title, 11.5, 600) > b.w && st.cfg.look.marquee && st.look.animations {
                    ui.out.marquee = Some((b, t.title.clone(), Ui::style(11.5, 600, c.text, Align::Left)));
                } else {
                    ui.center(&t.title, b, 11.5, 600, c.text);
                }
            });
            f.add(19.0, |ui, r| ui.out.wave = Some((r.center(26.0, 16.0), music_color_on(st, c))));
            f.gap(9.0);
        }
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            let left = t.left().as_secs_f32();
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                ui.p.ring(r.cx(), r.cy(), 12.0, 3.0, left / t.total.max(1) as f32, c.accent, c.track);
                ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 11.0, c.dim);
            });
            f.caption(&countdown(left.ceil() as i64), 12.0, c.text);
            f.add(30.0, |ui, r| {
                let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
                ui.icon_button(r.center(30.0, 30.0), gl, l, Act::TimerPause);
            });
            f.gap(5.0);
        }
        Pill::Stopwatch => {
            let text = smooth_core::alarms::format_stopwatch(st.stopwatch.secs());
            f.gap(8.0);
            f.add(24.0, |ui, r| ui.p.icon(g::CLOCK, r, 15.0, c.accent));
            f.caption(&text, 12.0, c.text);
            f.add(30.0, |ui, r| {
                ui.icon_button(r.center(30.0, 30.0), g::PAUSE, tr("Pause"), Act::StopwatchToggle);
            });
            f.gap(5.0);
        }
        Pill::Alarm => {
            let Some(r) = &st.ringing else { return };
            let time = st.clock(r.hour as i64 * 60 + r.minute as i64);
            f.gap(8.0);
            f.add(24.0, |ui, q| ui.p.icon(g::BELL, q, 15.0, c.warn));
            f.caption(&time, 12.0, c.text);
            f.add(30.0, |ui, q| {
                ui.icon_button(q.center(30.0, 30.0), g::CLOCK, tr("Snooze"), Act::AlarmSnooze);
            });
            f.add(30.0, |ui, q| {
                ui.icon_button(q.center(30.0, 30.0), g::CLOSE, tr("Stop"), Act::AlarmDismiss);
            });
            f.gap(5.0);
        }
        Pill::Agents => {
            let list = st.busy_agents();
            let waits = list.first().is_some_and(|a| a.phase.waits());
            f.gap(10.0);
            f.add(24.0, |ui, r| match st.t3() {
                Some(a) => ui.picture(&IconRef::App(a.id.clone()), r.center(24.0, 24.0)),
                None => ui.p.icon(g::CODE, r, 16.0, c.dim),
            });
            f.caption(&list.len().to_string(), 12.0, if waits { c.warn } else { c.text });
            f.gap(8.0);
        }
        Pill::Shot => {
            let Some(place) = shot_place(st) else { return };
            f.gap(place.y);
            f.add(place.h, |ui, r| shot_picture(ui, st, r.center(place.w, place.h)));
            f.gap(2.0);
            f.caption(tr("Shot"), 10.0, c.text);
            f.gap(4.0);
            shot_dismiss(f);
            f.gap(5.0);
        }
        Pill::Next(i) => {
            let min = (st.events[i].start - st.now + 59) / 60;
            f.gap(10.0);
            f.add(20.0, |ui, r| ui.p.icon(g::CALENDAR, r, 15.0, c.accent));
            f.caption(&if min > 0 { format!("{min} min") } else { tr("now").into() }, 11.0, c.text);
            f.gap(8.0);
        }
        _ => f.add(PILL_H, |ui, r| ui.p.icon(g::HOME, r, 17.0, c.accent)),
    }
}

fn side(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    let day = Date::of(st.now);
    match i {
        Island::Pill => return side_pill(f, st, ctx),
        Island::Status => return side_status(f, st),
        Island::Language => {
            if let Some(l) = st.typing_in() {
                f.add(44.0, |ui, r| ui.center(&l.short, r, 12.0, 600, c.text));
            }
            return;
        }
        Island::Notes => {
            f.add(H, |ui, r| ui.p.icon(g::NOTE, r, 16., c.text));
            return;
        }
        Island::Desktop => {
            let col = if st.desktop.is_empty() { c.text } else { c.accent };
            f.add(H, |ui, r| ui.p.icon(g::SCREEN, r, 15.0, col));
            return;
        }
        Island::Folder => {
            f.add(H, |ui, r| ui.p.icon(g::FOLDER, r, 15.0, c.text));
            return;
        }
        Island::Wallpaper => {
            f.gap(5.0);
            f.add(54.0, |ui, r| {
                let r = r.inset(5.0, 0.0);
                match &st.wallpaper {
                    Some(b) => ui.p.image(b, r, 15.0, 1.0),
                    None => ui.p.fill(r, 15.0, c.track),
                }
            });
            return f.gap(5.0);
        }
        _ => {}
    }
    f.gap(9.0);
    match i {
        Island::Sound => {
            let ink = if st.sound.muted { c.dim } else { c.text };
            f.add(20.0, |ui, r| ui.p.icon(volume_glyph(st), r, 15.0, ink));
            f.caption(&percent(st.sound.volume), 11.5, ink);
        }
        Island::Memory => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            gauge(f, v, g::MEMORY);
            f.caption(&percent(v), 11.5, c.text);
        }
        Island::Cpu => {
            gauge(f, st.stats.cpu, g::CPU);
            f.caption(&percent(st.stats.cpu), 11.5, c.text);
            f.add(14.0, |ui, r| {
                let samples: Vec<_> = st.cpu.iter().copied().collect();
                ui.p.chart(r.inset(8.0, 1.0), &samples, 1.3, load_color(&c, st.stats.cpu), true);
            });
        }
        Island::Gpu => {
            let t = gpu_bar_text(st.cfg.bar.gpu, st.gpu.as_ref());
            if let Some(g) = &st.gpu {
                let ring = if t.hot { c.warn } else { load_color(&c, g.load) };
                let icon = if t.hot { c.warn } else { c.dim };
                f.add(24.0, |ui, r| {
                    ui.p.ring(r.cx(), r.cy(), 11.0, 2.4, g.load, ring, c.track);
                    ui.p.icon(g::GPU, r, 10.0, icon);
                });
            } else {
                f.add(24.0, |ui, r| ui.p.icon(g::GPU, r, 14.0, c.dim));
            }
            if let Some(load) = &t.load {
                f.caption(load, 11.5, if st.gpu.is_some() { c.text } else { c.dim });
            }
            if let Some(heat) = &t.heat {
                let col = if t.hot { c.warn } else if t.load.is_some() { c.dim } else { c.text };
                f.caption(heat, 11.0, col);
            }
        }
        Island::Disk => {
            let d = st.stats.disks.first().cloned().unwrap_or_default();
            if st.cfg.bar.disk == DiskShows::Free {
                gauge(f, if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 }, g::DISK);
                f.amount(&bytes(d.free), c.text, c.dim);
            } else {
                gauge(f, d.busy, g::DISK);
                f.caption(&percent(d.busy), 11.5, c.text);
            }
        }
        Island::Network => {
            for (gl, v) in [('↓', st.stats.down), ('↑', st.stats.up)] {
                f.add(15.0, |ui, r| ui.center(&gl.to_string(), r, 12.0, 600, c.accent));
                f.amount(&bytes(v as u64), c.text, c.dim);
            }
        }
        Island::Ai => {
            let cfg = &st.cfg.ai;
            if on_bar(st).next().is_none() {
                f.add(24.0, |ui, r| ui.p.icon(g::BOLT, r, 15.0, c.dim));
            } else if cfg.detail == Detail::Rings {
                f.add(24.0, |ui, r| {
                    limit_back(ui, r.center(26.0, 26.0), 13.0);
                    for (n, (p, w)) in on_bar(st).take(3).enumerate() {
                        let v = w.used / 100.0;
                        ui.p.ring(r.cx(), r.cy(), 10.6 - 3.7 * n as f32, 2.3, cfg.shown(v), ai_ring_color(p, v), ai_ring_track(p, &c, v));
                    }
                });
            } else {
                for (n, (p, w)) in on_bar(st).enumerate() {
                    if n > 0 {
                        f.gap(6.0);
                    }
                    let v = w.used / 100.0;
                    f.add(18.0, |ui, r| {
                    limit_back(ui, r.center(20.0, 20.0), 10.0);
                    ui.p.ring(r.cx(), r.cy(), 7.5, 2.5, cfg.shown(v), ai_ring_color(p, v), ai_ring_track(p, &c, v));
                });
                    if cfg.detail == Detail::Names {
                        f.caption(&p.name, 10.5, c.dim);
                    }
                    f.add(19.0, |ui, r| {
                        limit_back(ui, r.inset(1.0, 0.0), 7.0);
                        ui.center(&percent(cfg.shown(v)), r, 11.0, 600, limit_color(v));
                    });
                }
            }
        }
        Island::Github => {
            let today = st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2);
            f.add(19.0, |ui, r| ui.p.icon(g::CODE, r, 14.0, c.dim));
            f.caption(&today.to_string(), 11.5, c.text);
            f.add(8.0, |ui, r| {
                for n in 0..7 {
                    let level = st.github.iter().find(|d| d.0 == day.add(n - 6)).map_or(0, |d| d.1);
                    ui.p.fill(rect(r.cx() - 13.5 + n as f32 * 4.0, r.cy() - 1.5, 3.0, 3.0), 1.0, level_color(&c, level));
                }
            });
        }
        Island::ScreenTime => {
            f.add(20.0, |ui, r| ui.p.icon(g::TIMER, r, 15.0, c.dim));
            f.amount(&span(st.screen.total(day)), c.text, c.text);
        }
        _ => {}
    }
    f.gap(8.0);
}

fn call_time(seconds: u64) -> (String, f32) {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    let time = if h == 0 { format!("{m}:{s:02}") } else { format!("{h}:{m:02}:{s:02}") };
    (time, 62.0)
}

/// Discord's mark, with a ring while you speak. A click opens its window.
fn discord_mark(ui: &mut Ui, r: Rect, sign: Option<crate::discord::Sign>, time: &str) {
    let green = call_green(ui.c);
    let (x, y) = (r.cx(), r.cy());
    let (blue, white) = (rgb(0x5865f2), rgb(0xffffff));
    ui.p.circle(x, y, 13.0, blue);
    if sign == Some(crate::discord::Sign::Speaking) {
        ui.p.arc(x, y, 14.0, 2.0, 0.0, 1.0, green);
    }
    // A small controller silhouette, independent of Discord's install directory.
    ui.p.hills(rect(x-9.0, y-6.5, 18.0, 10.0), &[(0.17,0.12),(0.32,0.0),(0.38,0.16),(0.62,0.16),(0.68,0.0),(0.83,0.12)], white, white);
    for side in [-1.0, 1.0] {
        ui.p.circle(x + side * 5.85, y + 3.2, 2.45, white);
        ui.p.circle(x + side * 3.1, y + 0.3, 1.65, blue);
    }
    let spot = ui.icon_spot(r.center(30.0, 30.0), tr("Open Discord"), 15.0, Act::DiscordOpen);
    spot.detail = time.into();
    spot.alt = Act::Open(What::Menu(Menu::Bar));
}
fn call_green(c: Palette) -> Color {
    if c.dark { rgb(0x62e6a4) } else { rgb(0x007344) }
}
fn discord_time(ui: &mut Ui, r: Rect, time: &str, size: f32) {
    let scale = ((r.w - 3.0) / ui.p.measure(time, size, 600).max(1.0)).min(1.0);
    ui.center(time, r, size * scale, 600, call_green(ui.c));
}
fn discord_button(ui: &mut Ui, r: Rect, button: crate::discord::Button, sign: Option<crate::discord::Sign>) {
    use crate::discord::{Button, Sign};
    let c = ui.c;
    let (glyph, name) = match button {
        Button::Mic => (g::MIC, tr("Microphone")),
        Button::Audio => (g::HEADPHONES, tr("Headphones")),
    };
    let off = sign.map(|s| s == Sign::Deafened || matches!(button, Button::Mic) && s == Sign::Muted);
    let action = match (button, off) {
        (Button::Mic, Some(false)) => tr("Mute microphone"),
        (Button::Mic, Some(true)) => tr("Unmute microphone"),
        (Button::Audio, Some(false)) => tr("Mute"),
        (Button::Audio, Some(true)) => tr("Unmute"),
        (_, None) => name,
    };
    let red = off == Some(true);
    let back = if red { rgb(0xd43749) } else { c.text.alpha(if c.dark { 0.13 } else { 0.10 }) };
    let ink = if red { rgb(0xffffff) } else if off.is_none() { c.text.alpha(0.48) } else { c.text };
    ui.p.circle(r.cx(), r.cy(), 14.5, back);
    ui.p.icon(glyph, r, 15.5, ink);
    if red {
        let slash = r.center(13.5, 13.5);
        let line = [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0];
        ui.p.chart(slash, &line, 3.9, back, false);
        ui.p.chart(slash, &line, 1.65, ink, false);
    }
    let spot = ui.icon_spot(r.center(32.0, 32.0), action, 16.0, Act::DiscordToggle(button));
    spot.alt = Act::Open(What::Menu(Menu::Bar));
    if let Some(off) = off {
        spot.role = Role::Toggle(!off);
    } else {
        spot.detail = tr("State unknown, you can still click").into();
        spot.tip = Some(spot.detail.clone());
    }
}

fn discord(f: &mut Flow, st: &State) {
    use crate::discord::Button;
    let Some((secs, sign)) = st.discord.view() else { return };
    let (time, width) = call_time(secs);
    let column = f.column;
    f.gap(5.0);
    f.add(30.0, |ui, r| discord_mark(ui, r, sign, &time));
    f.add(if column { 22.0 } else { width }, |ui, r| discord_time(ui, r, &time, if column { 11.5 } else { 14.0 }));
    for button in [Button::Mic, Button::Audio] {
        f.add(33.0, |ui, r| discord_button(ui, r, button, sign));
    }
    f.gap(4.0);
}

/// The same in one row, under the pictures of Discord's windows.
pub fn discord_strip(ui: &mut Ui, r: Rect) {
    use crate::discord::Button;
    let Some((secs, sign)) = ui.st.discord.view() else { return };
    let (time, width) = call_time(secs);
    let mut a = r.center(30.0 + width + 66.0 + 20.0, 40.0);
    ui.p.fill(a, 20.0, ui.c.card);
    a = a.inset(10.0, 0.0);
    discord_mark(ui, a.cut_left(30.0), sign, &time);
    discord_time(ui, a.cut_left(width), &time, 14.0);
    discord_button(ui, a.cut_left(33.0), Button::Mic, sign);
    discord_button(ui, a, Button::Audio, sign);
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    if i == Island::Discord {
        return discord(f, st);
    }
    if f.column && !matches!(i, Island::Apps | Island::Tray) {
        return side(f, st, ctx, i);
    }
    let c = f.c;
    let day = Date::of(st.now);
    match i {
        Island::Pill => return pill(f, st, ctx),
        Island::Apps => return apps(f, st, ctx),
        Island::Tray => return tray(f, st, ctx),
        Island::Language => {
            let Some(l) = st.typing_in() else { return };
            // As wide as the widest of them, so that nothing moves when it changes.
            let w = st.languages.iter().map(|l| f.sh.measure(&l.short, 12.5, 600, None).0).fold(0.0, f32::max).ceil() + 1.0;
            f.gap(11.0);
            f.add(w, |ui, r| ui.center(&l.short, r, 12.5, 600, c.text));
            return f.gap(11.0);
        }
        Island::Notes => {
            f.add(H, |ui, r| ui.p.icon(g::NOTE, r, 16., c.text));
            return;
        }
        Island::Desktop => {
            let col = if st.desktop.is_empty() { c.text } else { c.accent };
            f.add(H, |ui, r| ui.p.icon(g::SCREEN, r, 15.0, col));
            return;
        }
        Island::Status => {
            f.gap(6.0);
            download_ring(f, st);
            let chunk = |f: &mut Flow, label: &str, detail: String, act: Act, draw: &mut dyn FnMut(&mut Flow)| {
                let from = f.x;
                // The clickable area goes under what is drawn, so reserve it first.
                f.gap(9.0);
                draw(f);
                f.gap(9.0);
                let r = rect(from, 4.0, f.x - from, f.h - 8.0);
                if let Some(ui) = &mut f.ui {
                    let s = ui.spot(r, label, 16.0, act);
                    s.alt = Act::Open(What::Menu(Menu::Bar));
                    s.detail = detail;
                }
            };
            if let Some(w) = &st.weather {
                chunk(f, tr("Weather"), degrees(st, w.temp), Act::Toggle(What::Weather), &mut |f| {
                    f.text(sky_glyph(w.sky, w.day), 14.0, 400, c.text);
                    f.gap(5.0);
                    f.text(&degrees(st, w.temp), 13.0, 600, c.text);
                });
            }
            let now = format!("{}, {}", if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name }, percent(st.sound.volume));
            chunk(f, tr("Quick settings"), now, Act::Toggle(What::Quick(Quick::Main)), &mut |f| {
                if !st.in_use.microphone.is_empty() {
                    f.icon(g::MIC, 13.0, c.warn);
                    f.gap(7.0);
                }
                if !st.in_use.camera.is_empty() {
                    f.icon(g::CAMERA, 13.0, c.good);
                    f.gap(7.0);
                }
                f.icon(net_glyph(st), 15.0, if st.net.online { c.text } else { c.dim });
                // The sound has an island of its own, unless that was taken off.
                if !st.cfg.bar.shows(Island::Sound) {
                    f.gap(8.0);
                    f.icon(volume_glyph(st), 15.0, if st.sound.muted { c.dim } else { c.text });
                }
                if let Some(b) = &st.battery {
                    f.gap(8.0);
                    f.icon(battery_glyph(b), 17.0, if b.percent <= 10 && !b.plugged { c.bad } else { c.text });
                    f.gap(3.0);
                    f.sized(&format!("{}%", b.percent), "88%", 12.5, 400, c.dim);
                }
            });
            let unseen = (st.unseen_island() == Some(Island::Status)).then(|| unseen_text(st.unseen_notes()));
            let now = smooth_core::i18n::long_date(day) + ", " + &st.clock(minutes(st.now));
            let now = match &unseen {
                Some(says) => format!("{now} · {says}"),
                None => now,
            };
            chunk(f, tr("Home"), now, Act::Toggle(What::Home), &mut |f| {
                f.text(&format!("{} {}", weekday_short(day.weekday()), day.d), 13.0, 400, c.dim);
                f.gap(7.0);
                f.sized(&st.clock(minutes(st.now)), &st.clock(20 * 60), 13.5, 600, c.text);
            });
            if let (Some(says), Some(ui)) = (unseen, &mut f.ui) {
                if let Some(s) = ui.out.spots.last_mut() {
                    s.tip = Some(says);
                }
            }
            f.gap(6.0);
            return;
        }
        _ => {}
    }
    f.gap(10.0);
    match i {
        Island::Sound => {
            let s = &st.sound;
            f.gap(3.0);
            f.icon(volume_glyph(st), 15.0, if s.muted { c.dim } else { c.text });
            f.gap(7.0);
            f.sized(&percent(s.volume), "88%", 13.0, 600, if s.muted { c.dim } else { c.text });
        }
        Island::Memory => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            gauge(f, v, g::MEMORY);
            f.gap(8.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            f.gap(6.0);
            f.sized(&bytes(s.mem_used), &bytes(s.mem_total), 12.5, 400, c.dim);
        }
        Island::Cpu => {
            let v = st.stats.cpu;
            f.icon(g::CPU, 15.0, c.dim);
            f.gap(7.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            f.gap(8.0);
            f.add(52.0, |ui, r| {
                let mut h: Vec<f32> = st.cpu.iter().copied().collect();
                while h.len() < 30 {
                    h.insert(0, 0.0);
                }
                ui.p.chart(rect(r.x, 11.0, r.w, r.h - 22.0), &h[h.len() - 30..], 1.6, load_color(&c, v), true);
            });
        }
        Island::Gpu => {
            let t = gpu_bar_text(st.cfg.bar.gpu, st.gpu.as_ref());
            let has = st.gpu.is_some();
            f.icon(g::GPU, 15.0, if t.hot { c.warn } else { c.dim });
            f.gap(7.0);
            if let Some(load) = &t.load {
                f.sized(load, "100%", 13.0, 600, if has { c.text } else { c.dim });
            }
            if let Some(heat) = &t.heat {
                if t.load.is_some() {
                    f.gap(6.0);
                    f.sized(heat, "100°C", 12.5, 600, if t.hot { c.warn } else { c.dim });
                } else {
                    f.sized(heat, "100°C", 13.0, 600, if t.hot { c.warn } else { c.text });
                }
            }
        }
        Island::Disk => {
            let d = st.stats.disks.first().cloned().unwrap_or_default();
            match st.cfg.bar.disk {
                DiskShows::Free => {
                    let v = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
                    gauge(f, v, g::DISK);
                    f.gap(8.0);
                    f.text(&bytes(d.free), 13.0, 600, c.text);
                    f.gap(5.0);
                    f.text(tr("free"), 12.5, 400, c.dim);
                }
                DiskShows::Activity => {
                    gauge(f, d.busy, g::DISK);
                    f.gap(8.0);
                    f.sized(&percent(d.busy), "88%", 13.0, 600, c.text);
                }
            }
        }
        Island::Network => {
            for (glyph, v) in [('↓', st.stats.down), ('↑', st.stats.up)] {
                f.text(&glyph.to_string(), 13.0, 600, c.accent);
                f.gap(4.0);
                f.sized(&speed(v), "88.8 MB/s", 12.5, 400, c.text);
                f.gap(if glyph == '↓' { 8.0 } else { 0.0 });
            }
        }
        Island::Ai => {
            let mut any = false;
            let cfg = &st.cfg.ai;
            if cfg.detail == Detail::Rings && on_bar(st).next().is_some() {
                // One small thing, quiet until a limit is nearly used up. The rest is a click away.
                f.x = (f.h - 24.0) / 2.0;
                f.add(24.0, |ui, r| {
                    limit_back(ui, r.center(26.0, 26.0), 13.0);
                    for (i, (p, w)) in on_bar(st).take(3).enumerate() {
                        let v = w.used / 100.0;
                        ui.p.ring(r.cx(), r.cy(), 10.6 - 3.7 * i as f32, 2.3, cfg.shown(v), ai_ring_color(p, v), ai_ring_track(p, &c, v));
                    }
                });
                f.x += (f.h - 24.0) / 2.0;
                return;
            }
            for (p, w) in on_bar(st) {
                let v = w.used / 100.0;
                let shown = cfg.shown(v);
                f.gap(if any { 12.0 } else { 0.0 });
                any = true;
                f.add(20.0, |ui, r| {
                    limit_back(ui, r.center(22.0, 22.0), 11.0);
                    ui.p.ring(r.cx(), r.cy(), 8.5, 3.0, shown, ai_ring_color(p, v), ai_ring_track(p, &c, v));
                });
                f.gap(7.0);
                if cfg.detail == Detail::Names {
                    f.text(&p.name, 12.5, 400, c.dim);
                    f.gap(5.0);
                }
                f.add(44.0, |ui, r| {
                    limit_back(ui, r.center(44.0, 20.0), 8.0);
                    ui.center(&percent(shown), r, 13.0, 600, limit_color(v));
                });
            }
            if !any {
                f.icon(g::BOLT, 14.0, c.dim);
                f.gap(7.0);
                f.text(tr("AI limits"), 12.5, 400, c.dim);
            }
        }
        Island::Github => {
            let today = st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2);
            f.icon(g::CODE, 14.0, c.dim);
            f.gap(8.0);
            f.text(&today.to_string(), 13.0, 600, c.text);
            f.gap(5.0);
            f.text(tr("today"), 12.5, 400, c.dim);
            f.gap(9.0);
            for i in (0..7).rev() {
                let level = st.github.iter().find(|d| d.0 == day.add(-i)).map_or(0, |d| d.1);
                f.add(10.0, |ui, r| ui.p.fill(r.center(10.0, 10.0), 3.0, level_color(&c, level)));
                f.gap(if i > 0 { 3.0 } else { 0.0 });
            }
        }
        Island::ScreenTime => {
            for (id, _) in st.screen.top(day, 3) {
                f.add(20.0, |ui, r| ui.tile(&id, r.center(20.0, 20.0)));
                f.gap(3.0);
            }
            f.gap(5.0);
            f.text(&span(st.screen.total(day)), 13.0, 600, c.text);
        }
        Island::Wallpaper => {
            f.x = 5.0;
            f.add(74.0, |ui, r| {
                let r = r.inset(0.0, 5.0);
                match &st.wallpaper {
                    Some(b) => ui.p.image(b, r, r.h / 2.0, 1.0),
                    None => ui.p.fill(r, r.h / 2.0, c.track),
                }
            });
            f.gap(5.0);
            return;
        }
        Island::Folder => {
            let name = st.bar_folder_name();
            f.gap(2.0);
            f.icon(g::FOLDER, 15.0, c.dim);
            f.gap(6.0);
            let w = f.sh.measure(&name, 13.0, 600, None).0.ceil().min(110.0) + 1.0;
            f.add(w, |ui, r| ui.text(&name, r, 13.0, 600, c.text));
        }
        _ => {}
    }
    f.gap(14.0);
}

/// Seconds since 1970 in UTC; the state keeps local time.
pub fn utc(_: &State) -> i64 {
    smooth_platform::util::now()
}
pub fn level_color(c: &Palette, level: u8) -> Color {
    match level {
        0 => c.track,
        n => c.accent.alpha([0.35, 0.55, 0.78, 1.0][(n as usize - 1).min(3)]),
    }
}

/// Tooltip for an app button, adding its known progress percentage (e.g. `Explorer · 45%`).
pub fn app_tip(name: &str, progress: Option<smooth_platform::tray::Progress>) -> String {
    use smooth_platform::tray::Progress::*;
    match progress {
        Some(Going(v) | Paused(v) | Failed(v)) => format!("{name} · {}", percent(v)),
        _ => name.to_string(),
    }
}

fn apps(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    let icon = st.cfg.bar.icon_size;
    f.gap(5.0);
    f.add(SLOT, |ui, r| {
        let a = r.center(36.0, 32.0);
        ui.out.sprites.push(Sprite { key: START.into(), r: a.center(icon, icon), draw: Drawn::Mark, magnify: true });
        let s = ui.spot(a, tr("Start"), 11.0, Act::Toggle(What::Start));
        s.alt = Act::Open(What::Menu(Menu::System));
        s.pic = Some(START.into());
    });
    let tasks = st.tasks_on(ctx.monitor);
    let n = tasks.len().min(ctx.apps);
    for t in &tasks[..n] {
        f.add(SLOT, |ui, r| {
            let name = st.app_name(&t.id);
            let on = t.windows.contains(&st.active);
            let alert = st.alert(t);
            let open = if t.windows.is_empty() { String::new() } else { format!(", {}", plural(t.windows.len() as u64, "window", "windows", ["окно", "окна", "окон"])) };
            let mark = st.icon_mark(t);
            let tip = app_tip(&name, mark.as_ref().and_then(|m| m.progress));
            let s = ui.spot(r.center(38.0, 34.0), &format!("{name}{open}"), 11.0, Act::App(t.id.clone()));
            s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            s.tip = Some(tip);
            s.drag = Some(t.id.clone());
            s.pic = s.drag.clone();
            let edge = st.edge_on(ctx.monitor);
            let (dx, dy) = edge.xy(0.0, if edge.vertical() && edge.far() { 1.0 } else { -1.0 });
            let icon = r.center(icon, icon).offset(dx, dy);
            let key = st.cfg.bar.icons.get(&t.id).unwrap_or(&t.id);
            let draw = match ui.st.bar_icon(key) {
                Some(b) => Drawn::Icon(b, 1.0),
                None => Drawn::Letter(name),
            };
            ui.out.sprites.push(Sprite { key: t.id.clone(), r: icon, draw, magnify: true });
            if let Some(m) = mark {
                ui.out.marks.insert(t.id.clone(), m);
            }
            if !t.windows.is_empty() {
                let w = if on {
                    16.0
                } else if t.windows.len() > 1 {
                    9.0
                } else {
                    4.0
                };
                let col = if alert {
                    c.warn
                } else if on {
                    c.accent
                } else {
                    c.faint
                };
                let dot = if edge.vertical() {
                    let x = if edge.far() { r.x + 2.6 } else { r.right() - 6.0 };
                    rect(x, r.cy() - w / 2.0, 3.4, w)
                } else {
                    rect(r.cx() - w / 2.0, r.bottom() - 6.0, w, 3.4)
                };
                ui.out.sprites.push(Sprite { key: format!("dot:{}", t.id), r: dot, draw: Drawn::Dot(col), magnify: false });
            }
        });
    }
    if n < tasks.len() {
        f.add(SLOT, |ui, r| {
            let alert = tasks[n..].iter().any(|t| st.alert(t));
            ui.p.icon(g::MORE, r, 16.0, if alert { c.warn } else { c.dim });
            ui.spot(r.center(36.0, 32.0), tr("More apps"), 11.0, Act::Toggle(What::Widget(Island::Apps)));
        });
    }
    f.gap(5.0);
}

/// What an agent is up to.
pub fn doing(p: Phase) -> &'static str {
    match p {
        Phase::Question => tr("Waiting for your answer"),
        Phase::Approval => tr("Waiting for your permission"),
        Phase::Failed => tr("Stopped by an error"),
        Phase::Done => tr("Finished"),
        Phase::Working | Phase::Idle => tr("At work"),
    }
}
pub fn greeting(st: &State) -> String {
    let hello = match minutes(st.now) / 60 {
        5..=11 => tr("Good morning"),
        12..=17 => tr("Good afternoon"),
        18..=22 => tr("Good evening"),
        _ => tr("Good night"),
    };
    let name = if st.cfg.general.name.is_empty() { st.user.split(' ').next().unwrap_or("") } else { &st.cfg.general.name };
    if name.is_empty() {
        hello.into()
    } else {
        format!("{hello}, {name}")
    }
}
/// The colour of the album cover, if that is wanted and there is one.
pub fn music_color(st: &State) -> Color {
    music_color_on(st, st.active_pal())
}
pub fn music_color_on(st: &State, pal: Palette) -> Color {
    let col = st.shown_cover().and_then(|c| c.2).filter(|_| st.cfg.look.album_colour).unwrap_or(pal.accent);
    if st.cfg.bar.music_glass && pal.dark { smooth_core::color::readable(col) } else { col }
}

/// Where the picture of a screenshot sits in the pill. In a bar at the side it stands upright and shows the middle.
pub fn shot_place(st: &State) -> Option<Rect> {
    let p = st.stash.get(st.shot?.id)?.picture?;
    if column(st, Island::Pill) {
        let h = (SHOT_H * p.h as f32 / p.w.max(1) as f32).clamp(SHOT_TALL, 64.0).round();
        return Some(rect((PILL_H - SHOT_H) / 2.0, SHOT_GAP, SHOT_H, h));
    }
    let w = (SHOT_H * p.w as f32 / p.h.max(1) as f32).clamp(SHOT_H, 64.0).round();
    Some(rect(SHOT_GAP, (PILL_H - SHOT_H) / 2.0, w, SHOT_H))
}

fn shot_picture(ui: &Ui, st: &State, r: Rect) {
    let Some((shot, item)) = st.shot.and_then(|s| Some((s, st.stash.get(s.id)?))) else { return };
    match item.face().and_then(|p| st.icon(&format!("{}{p}", crate::icons::BIG))) {
        Some(b) if !shot.away => {
            ui.p.image(&b, r, SHOT_ROUND, 1.0);
            ui.p.stroke(r, SHOT_ROUND, 1.0, ui.c.line);
        }
        // Its place, until it is there.
        _ => ui.p.fill(r, SHOT_ROUND, ui.c.track),
    }
}

fn shot_dismiss(f: &mut Flow) {
    let c = f.c;
    f.add(30.0, |ui, r| {
        let box_r = r.center(30.0, 30.0);
        let fill = c.text.alpha(if c.dark { 0.10 } else { 0.07 });
        ui.p.circle(box_r.cx(), box_r.cy(), 13.0, fill);
        ui.p.icon(g::CLOSE, box_r, 11.5, c.text.alpha(0.78));
        ui.icon_spot(box_r, tr("Dismiss"), 15.0, Act::ShotDismiss);
    });
}

fn pill(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    if st.small() {
        // One more icon next to those of the apps: a note that is easy to make out, or the cover.
        if st.cfg.bar.music == Music::Dots {
            f.gap(11.0);
            f.add(26.0, |ui, r| ui.out.wave = Some((r.center(26.0, 20.0), music_color_on(st, c))));
            return f.gap(11.0);
        }
        let playing = st.track.is_some() && st.pill() == Pill::Media;
        let cover = st.cover.as_ref().filter(|_| playing && st.cfg.bar.music == Music::Cover);
        let icon = st.cfg.bar.icon_size;
        let size = small_art(st, f.column).unwrap_or(icon);
        f.gap(11.0);
        f.add(size, |ui, r| {
            let r = r.center(size, size);
            if let Some(k) = cover {
                if st.cfg.bar.music_record {
                    ui.out.record = Some((r, RecordArt::Cover(k.1.clone())));
                } else {
                    ui.p.exactly(|p| p.image(&k.1, r, icon * crate::tile::ROUND, 1.0));
                }
            } else if playing && st.cfg.bar.music_record {
                ui.out.record = Some((r, RecordArt::Note));
            } else if playing {
                music_icon(ui.p, r, icon * crate::tile::ROUND);
            } else {
                ui.p.icon(g::MUSIC, r, 17.0, c.dim);
            }
        });
        return f.gap(11.0);
    }
    match st.pill() {
        Pill::Idle => {
            f.gap(18.0);
            f.add(8.0, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.5, c.accent));
            f.gap(9.0);
            f.text(&greeting(st), 13.5, 600, c.text);
            f.gap(20.0);
        }
        Pill::Agents => {
            let list = st.busy_agents();
            let Some(a) = list.first() else { return };
            let waits = a.phase.waits();
            f.gap(11.0);
            f.add(26.0, |ui, r| match st.t3() {
                Some(a) => ui.picture(&IconRef::App(a.id.clone()), r.center(26.0, 26.0)),
                None => ui.p.icon(g::CODE, r, 16.0, c.dim),
            });
            f.gap(10.0);
            let n = list.len() as u64;
            let title = match n {
                1 => a.title.clone(),
                _ if waits => plural(n, "agent waits for you", "agents wait for you", ["агент ждёт вас", "агента ждут вас", "агентов ждут вас"]),
                _ => plural(n, "agent at work", "agents at work", ["агент работает", "агента работают", "агентов работают"]),
            };
            let w = f.sh.measure(&title, 13.0, 600, None).0.ceil() + 2.0;
            f.add(w.clamp(60.0, 230.0), |ui, r| {
                if n > 1 {
                    return ui.text(&title, r, 13.0, 600, if waits { c.warn } else { c.text });
                }
                ui.text(&title, rect(r.x, r.cy() - 17.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(doing(a.phase), rect(r.x, r.cy(), r.w, 16.0), 11.5, 400, if waits { c.warn } else { c.dim });
            });
            f.gap(18.0);
        }
        Pill::Media => {
            let Some(t) = &st.track else { return };
            f.gap(8.0);
            f.add(MEDIA_ART, |ui, r| {
                let r = r.center(MEDIA_ART, MEDIA_ART);
                match &st.cover {
                    Some(k) if st.cfg.bar.music_record => ui.out.record = Some((r, RecordArt::Cover(k.1.clone()))),
                    Some(k) => ui.p.image(&k.1, r, 9.0, 1.0),
                    None if st.cfg.bar.music_record => ui.out.record = Some((r, RecordArt::Note)),
                    None => ui.picture(&IconRef::App(t.app.clone()), r),
                }
            });
            f.gap(10.0);
            let w = f.sh.measure(&t.title, 13.0, 600, None).0.max(f.sh.measure(&t.artist, 11.5, 400, None).0).ceil() + 2.0;
            let shown = w.clamp(60.0, 210.0);
            f.add(shown, |ui, r| {
                let full = ui.p.measure(&t.title, 13.0, 600);
                let (title, artist) = if t.artist.is_empty() { (r, None) } else { (rect(r.x, r.cy() - 17.0, r.w, 18.0), Some(rect(r.x, r.cy(), r.w, 16.0))) };
                let style = Ui::style(13.0, 600, c.text, Align::Left);
                if full > r.w && st.cfg.look.marquee && st.look.animations {
                    ui.out.marquee = Some((title, t.title.clone(), style));
                } else {
                    ui.p.text(&t.title, title, style);
                }
                if let Some(a) = artist {
                    ui.text(&t.artist, a, 11.5, 400, c.dim);
                }
            });
            f.gap(14.0);
            f.add(26.0, |ui, r| ui.out.wave = Some((r.center(26.0, 20.0), music_color_on(st, c))));
            f.gap(16.0);
        }
        Pill::Alarm => {
            let Some(a) = &st.ringing else { return };
            let time = st.clock(a.hour as i64 * 60 + a.minute as i64);
            f.gap(8.0);
            f.add(26.0, |ui, r| {
                let q = r.center(26.0, 26.0);
                ui.p.circle(q.cx(), q.cy(), 13.0, c.warn.alpha(0.24));
                ui.p.icon(g::BELL, q, 13.5, c.warn);
            });
            f.gap(8.0);
            f.text(&time, 14.0, 600, c.text);
            let label = if a.label.is_empty() { tr("Alarm") } else { a.label.as_str() };
            let lw = f.sh.measure(label, 12.5, 400, None).0.min(130.0).ceil() + 1.0;
            f.gap(7.0);
            f.add(lw, |ui, r| ui.text(label, r, 12.5, 400, c.dim));
            f.gap(10.0);
            let snooze_lbl = tr("Snooze");
            let snooze_w = f.sh.measure(snooze_lbl, 13.0, 600, None).0.ceil() + 26.0;
            f.add(snooze_w, |ui, r| {
                ui.button(r.center(r.w, 28.0), None, snooze_lbl, Kind::Normal, Act::AlarmSnooze);
            });
            f.gap(6.0);
            let stop_lbl = tr("Stop");
            let stop_w = f.sh.measure(stop_lbl, 13.0, 600, None).0.ceil() + 26.0;
            f.add(stop_w, |ui, r| {
                ui.button(r.center(r.w, 28.0), None, stop_lbl, Kind::Primary, Act::AlarmDismiss);
            });
            f.gap(8.0);
        }
        Pill::Stopwatch => {
            let secs = st.stopwatch.secs();
            let text = smooth_core::alarms::format_stopwatch(secs);
            let like = if secs >= 3600 { "8:88:88" } else { "88:88" };
            f.gap(12.0);
            f.icon(g::CLOCK, 15.0, c.accent);
            f.gap(8.0);
            f.sized(&text, like, 15.0, 600, c.text);
            f.gap(8.0);
            f.text(tr("Stopwatch"), 12.5, 400, c.dim);
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                ui.icon_button(r.center(30.0, 30.0), g::PAUSE, tr("Pause"), Act::StopwatchToggle);
            });
            f.gap(8.0);
        }
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            let left = t.left().as_secs_f32();
            f.gap(10.0);
            f.add(28.0, |ui, r| {
                ui.p.ring(r.cx(), r.cy(), 12.0, 3.0, left / t.total.max(1) as f32, c.accent, c.track);
                ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 11.0, c.dim);
            });
            f.gap(10.0);
            f.sized(&countdown(left.ceil() as i64), &countdown(t.total), 15.0, 600, c.text);
            f.gap(8.0);
            f.text(
                if t.paused.is_some() {
                    tr("Paused")
                } else if t.focus {
                    tr("Focus")
                } else {
                    tr("Timer")
                },
                12.5,
                400,
                c.dim,
            );
            f.gap(10.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
                ui.icon_button(r, gl, l, Act::TimerPause);
            });
            f.gap(8.0);
        }
        Pill::Reply => {
            let Some(reply) = &st.replying else { return };
            let n = &reply.note;
            match reply.stage {
                ReplyStage::Sent(_) => {
                    f.gap(14.0);
                    f.add(22.0, |ui, r| {
                        let q = r.center(22.0, 22.0);
                        ui.p.circle(q.cx(), q.cy(), 11.0, c.good.alpha(0.20));
                        ui.p.icon(g::CHECK, q, 12.0, c.good);
                    });
                    f.gap(9.0);
                    f.text(tr("Sent"), 13.5, 600, c.text);
                    f.gap(16.0);
                }
                ReplyStage::Sending => {
                    f.gap(14.0);
                    f.add(34.0, |ui, r| ui.sender(n, r.center(34.0, 34.0)));
                    f.gap(12.0);
                    let who = if n.title.is_empty() { &n.app } else { &n.title };
                    let status = tr("Sending…");
                    let w = f.sh.measure(who, 13.0, 600, None).0.max(f.sh.measure(status, 12.5, 400, None).0).clamp(110.0, 240.0).ceil() + 2.0;
                    f.add(w, |ui, r| {
                        ui.text(who, rect(r.x, 11.0, r.w, 20.0), 13.0, 600, c.text);
                        ui.text(status, rect(r.x, 31.0, r.w, 18.0), 12.5, 400, c.dim);
                    });
                    f.gap(18.0);
                }
                ReplyStage::Editing | ReplyStage::Failed => {
                    f.gap(14.0);
                    f.add(34.0, |ui, r| ui.sender(n, r.center(34.0, 34.0)));
                    f.gap(10.0);
                    let field_w = (ctx.w - 180.0).clamp(150.0, 248.0);
                    let block_w = field_w + 6.0 + 30.0 + 6.0 + 30.0;
                    f.add(block_w, |ui, r| {
                        let top = rect(r.x, 6.0, (r.w - 14.0).max(40.0), 16.0);
                        if reply.stage == ReplyStage::Failed {
                            ui.text(tr("Could not be sent, open the program"), top, 11.5, 600, c.bad);
                        } else {
                            let who = if n.title.is_empty() { n.app.as_str() } else { n.title.as_str() };
                            let body = n.body.replace('\n', " ");
                            let body = body.trim();
                            let line = if body.is_empty() {
                                who.to_string()
                            } else if who.is_empty() {
                                body.to_string()
                            } else {
                                format!("{who} · {body}")
                            };
                            ui.text(&line, top, 11.5, 400, c.dim);
                        }
                        let mut row = rect(r.x, 25.0, r.w, 30.0);
                        let field_r = row.cut_left(field_w);
                        let placeholder = n.reply.as_ref().map(|rp| rp.placeholder.as_str()).filter(|s| !s.is_empty()).unwrap_or(tr("Reply"));
                        ui.field(field_r, Field::Reply, placeholder, None, 13.0);
                        row.cut_left(6.0);
                        let send_r = row.cut_left(30.0).center(30.0, 30.0);
                        if !st.draft(Field::Reply).trim().is_empty() {
                            ui.p.circle(send_r.cx(), send_r.cy(), 14.5, c.accent);
                            ui.p.icon(g::SEND, send_r, 13.5, c.on_accent);
                            ui.icon_spot(send_r, tr("Send"), 15.0, Act::Submit(Field::Reply));
                        } else {
                            ui.p.circle(send_r.cx(), send_r.cy(), 14.5, c.track);
                            ui.p.icon(g::SEND, send_r, 13.5, c.faint);
                        }
                        row.cut_left(6.0);
                        let close_r = row.cut_left(30.0).center(30.0, 30.0);
                        ui.p.circle(close_r.cx(), close_r.cy(), 14.5, c.track);
                        ui.p.icon(g::CLOSE, close_r, 12.0, c.dim);
                        ui.icon_spot(close_r, tr("Cancel"), 15.0, Act::CancelReply);
                    });
                    f.gap(12.0);
                }
            }
        }
        Pill::Toast => {
            let Some(t) = &st.toast else { return };
            let (n, to) = (&t.note, &t.to);
            f.gap(16.0);
            f.add(32.0, |ui, r| match (to, smooth_core::color::Color::parse(&n.body)) {
                (To::Event(..), _) => ui.p.icon(g::CALENDAR, r, 20., c.accent),
                (To::Memo(_), _) => ui.p.icon(g::NOTE, r, 20., c.accent),
                (To::Devices(kind), _) => ui.p.icon(super::quick::device_glyph(*kind), r, 19.0, c.warn),
                (_, _) if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, r.center(34.0, 34.0)),
                (_, Some(picked)) => ui.p.fill(r.center(30.0, 30.0), 9.0, picked),
                (_, None) if n.app == smooth_core::NAME => super::welcome::mark(ui, r.center(26.0, 26.0)),
                (_, None) => ui.p.icon(g::BELL, r, 20.0, c.dim),
            });
            f.gap(13.0);
            let body = n.body.replace('\n', " · ");
            let w = f.sh.measure(&n.title, 13.5, 600, None).0.max(f.sh.measure(&body, 12.5, 400, None).0).clamp(150.0, 330.0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(if n.title.is_empty() { &n.app } else { &n.title }, rect(r.x, 11.0, r.w, 20.0), 13.5, 600, c.text);
                ui.text(if body.is_empty() { &n.app } else { &body }, rect(r.x, 31.0, r.w, 18.0), 12.5, 400, c.dim);
            });
            if let To::Event(_, Some(url)) = to {
                let label = tr("Open link");
                let w = f.sh.measure(label, 13.0, 600, None).0.ceil() + 24.0;
                f.gap(8.0);
                f.add(w, |ui, r| {
                    ui.button(r.center(w, 30.0), None, label, Kind::Normal, Act::Url(url.clone()));
                });
            } else if st.can_reply(n) && st.notes.contains(n) {
                let label = tr("Reply");
                let w = f.sh.measure(label, 13.0, 600, None).0.ceil() + 24.0;
                f.gap(8.0);
                f.add(w, |ui, r| {
                    ui.button(r.center(w, 30.0), None, label, Kind::Normal, Act::Reply(n.id));
                });
            }
            f.gap(8.0);
            f.add(32.0, |ui, r| {
                let box_r = r.center(32.0, 32.0);
                let fill = c.text.alpha(if c.dark { 0.10 } else { 0.07 });
                ui.p.circle(box_r.cx(), box_r.cy(), 13.0, fill);
                ui.p.icon(g::CLOSE, box_r, 11.5, c.text.alpha(0.78));
                ui.icon_spot(box_r, tr("Dismiss"), 16.0, Act::NoteDismiss(n.id));
                ui.out.countdown = Some(CountdownSpec {
                    r: box_r,
                    radius: 14.5,
                    width: 2.0,
                    color: c.accent,
                    track: c.track,
                    fraction: t.timer.fraction(std::time::Instant::now()),
                });
            });
            f.gap(12.0);
        }
        Pill::Shot => {
            let Some(place) = shot_place(st) else { return };
            f.gap(SHOT_GAP);
            f.add(place.w, |ui, r| shot_picture(ui, st, r.center(place.w, place.h)));
            f.gap(11.0);
            let (title, sub) = (tr("Screenshot"), tr("Drag it anywhere"));
            let w = f.sh.measure(title, 13.0, 600, None).0.max(f.sh.measure(sub, 11.5, 400, None).0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(title, rect(r.x, r.cy() - 17.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(sub, rect(r.x, r.cy(), r.w, 16.0), 11.5, 400, c.dim);
            });
            f.gap(10.0);
            shot_dismiss(f);
            f.gap(5.0);
        }
        Pill::Code => {
            let Some(k) = &st.code else { return };
            f.gap(18.0);
            f.icon(g::KEY, 14.0, c.dim);
            f.gap(9.0);
            f.text(&spaced(&k.digits), 16.0, 600, c.text);
            f.gap(10.0);
            f.icon(if k.copied { g::CHECK } else { g::COPY }, 14.0, if k.copied { c.good } else { c.dim });
            f.gap(18.0);
        }
        Pill::Volume => {
            let v = if st.sound.muted { 0.0 } else { st.sound.volume };
            f.gap(16.0);
            f.icon(volume_glyph(st), 16.0, c.text);
            f.gap(12.0);
            f.add(130.0, |ui, r| {
                ui.line(rect(r.x, r.cy() - 3.0, r.w, 6.0), v, st.sound.muted, false, "volume");
            });
            f.gap(12.0);
            f.sized(&percent(v), "100%", 13.0, 600, c.text);
            f.gap(16.0);
        }
        Pill::Next(i) => {
            let e = &st.events[i];
            let min = (e.start - st.now + 59) / 60;
            f.gap(16.0);
            f.icon(g::CALENDAR, 15.0, c.accent);
            f.gap(10.0);
            let w = f.sh.measure(&e.title, 13.0, 600, None).0.min(210.0).ceil() + 1.0;
            f.add(w, |ui, r| ui.text(&e.title, r, 13.0, 600, c.text));
            f.gap(8.0);
            f.text(&if min > 0 { format!("{} {min} min", tr("in")) } else { tr("now").to_string() }, 12.5, 400, c.dim);
            f.gap(18.0);
        }
    }
}

/// `482913` → `482 913`.
pub fn spaced(d: &str) -> String {
    let n = d.chars().count();
    if n < 5 || d.contains(['-', ' ']) {
        return d.into();
    }
    d.chars().take(n / 2).chain([' ']).chain(d.chars().skip(n / 2)).collect()
}

/// Volume of one app, shown beside its icon on the bar while turning the wheel on it.
pub fn app_volume(ui: &mut Ui) {
    let Some(v) = &ui.st.app_volume else { return };
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(14.0, 10.0);
    let key = st.cfg.bar.icons.get(&v.id).unwrap_or(&v.id);
    let icon = a.cut_left(30.0).center(30.0, 30.0);
    ui.speaker(key, v.muted, icon);
    a.cut_left(12.0);
    let mut top = a.cut_top(22.0);
    let says = if v.muted { tr("Muted").to_string() } else { percent(v.volume) };
    let w = (ui.p.measure(&says, 12.0, 600).ceil() + 8.0).max(40.0);
    ui.right(&says, top.cut_right(w), 12.0, 600, if v.muted { c.dim } else { c.text });
    ui.text(&st.app_name(&v.id), top, 12.5, 600, c.text);
    let line = rect(a.x, a.cy() - 3.0, a.w, 6.0);
    ui.line(line, v.volume, v.muted, false, "app-volume");
}

/// A one-time code from a notification.
pub fn code(ui: &mut Ui) {
    let Some(k) = &ui.st.code else { return };
    let c = ui.c;
    let mut a = ui.p.area().inset(22.0, 20.0);
    let mut head = a.cut_top(22.0);
    ui.icon_button(head.cut_right(24.0), g::CLOSE, tr("Close"), Act::Close);
    ui.p.icon(g::KEY, head.cut_left(18.0), 14.0, c.dim);
    head.cut_left(8.0);
    ui.text(&format!("{} {}", tr("Code from"), k.from), head, 13.0, 400, c.dim);
    a.cut_top(16.0);
    let row = a.cut_top(60.0);
    let n = k.digits.chars().count();
    let half = if n >= 5 { n / 2 } else { n };
    let (w, gap, mid) = (((row.w - 16.0) / n as f32 - 6.0).min(48.0), 6.0, 14.0);
    let total = n as f32 * w + (n as f32 - 1.0) * gap + if half < n { mid - gap } else { 0.0 };
    let mut x = row.cx() - total / 2.0;
    for (i, ch) in k.digits.chars().enumerate() {
        let r = rect(x, row.y, w, row.h);
        ui.p.fill(r, 13.0, if k.copied { c.good.alpha(0.22) } else { c.card });
        ui.center(&ch.to_string(), r, 28.0, 600, if k.copied { c.good } else { c.text });
        x += w + if i + 1 == half { mid } else { gap };
    }
    let b = a.cut_bottom(38.0);
    let (gl, l) = if k.copied { (g::CHECK, tr("Copied")) } else { (g::COPY, tr("Copy")) };
    ui.button(b, Some(gl), l, if k.copied { Kind::Normal } else { Kind::Primary }, Act::CopyCode);
}

#[cfg(test)]
mod tests {
    #[test]
    fn load_thresholds_are_inclusive_and_independent_of_accent() {
        use super::{load_color, rgb, Palette};

        for dark in [false, true] {
            let c = Palette::new(dark, rgb(0xff0033), 0.8);
            let other = Palette::new(dark, rgb(0x0044ff), 0.8);
            let yellow = if dark { c.warn } else { rgb(0xc5a600) };
            for (load, expected) in [(0.749, c.good), (0.75, yellow), (0.90, yellow), (0.901, c.bad)] {
                assert_eq!(load_color(&c, load), expected);
                assert_eq!(load_color(&other, load), expected);
            }
        }
    }

    #[test]
    fn call_time_reserves_the_same_space_across_hour_boundaries() {
        for (s, label) in [(0,"0:00"), (756,"12:36"), (3599,"59:59"), (3600,"1:00:00"), (36000,"10:00:00")] {
            assert_eq!(super::call_time(s), (label.into(), super::call_time(0).1));
        }
    }
    #[test]
    fn codes_are_split_in_half() {
        assert_eq!(super::spaced("482913"), "482 913");
        assert_eq!(super::spaced("1234"), "1234");
        assert_eq!(super::spaced("AB-12-CD"), "AB-12-CD");
    }

    #[test]
    fn pill_shows_running_stopwatch_and_prioritises_ringing_alarm() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: true, accent: None };
        let mut st = crate::state::State::new(Default::default(), look);
        assert_eq!(st.pill(), crate::state::Pill::Idle);
        st.stopwatch.toggle();
        assert_eq!(st.pill(), crate::state::Pill::Stopwatch);
        assert!(st.speaks());
        st.ringing = Some(crate::state::Ringing { id: 1, hour: 7, minute: 30, label: "Подъём".into(), since: std::time::Instant::now() });
        assert_eq!(st.pill(), crate::state::Pill::Alarm);
        assert!(st.speaks());
        assert!(!st.small());
    }

    #[test]
    fn unseen_dot_fits_inside_rounded_corners_of_every_island_shape() {
        use smooth_core::config::Island;
        use smooth_core::rect;
        let check = |w: f32, h: f32, island: Island, pill: crate::state::Pill, column: bool| {
            let area = rect(0.0, 0.0, w, h);
            let dot = super::unseen_dot_rect(area, island, &pill, column);
            assert!(dot.x >= 0.0 && dot.y >= 0.0 && dot.right() <= w && dot.bottom() <= h, "{island:?} {w}x{h} {dot:?}");
            let r = (w.min(h) / 2.0).min(24.0);
            let half = dot.w / 2.0;
            // Distance from the nearest corner arc centre must stay strictly inside the glass rim.
            let acx = if dot.cx() < w / 2.0 { r } else { w - r };
            let acy = if dot.cy() < h / 2.0 { r } else { h - r };
            let in_corner_x = dot.cx() < r || dot.cx() > w - r;
            let in_corner_y = dot.cy() < r || dot.cy() > h - r;
            if in_corner_x && in_corner_y {
                let edge = (dot.cx() - acx).hypot(dot.cy() - acy) + half;
                assert!(edge <= r - 1.0, "{island:?} {w}x{h} dot edge {edge} exceeds rim {r}");
            }
        };
        for (w, h, pill, col) in [
            (38.0, 40.0, crate::state::Pill::Media, false),
            (48.0, 40.0, crate::state::Pill::Media, false),
            (54.0, 40.0, crate::state::Pill::Media, false),
            (260.0, 40.0, crate::state::Pill::Media, false),
            (220.0, 40.0, crate::state::Pill::Idle, false),
            (360.0, 62.0, crate::state::Pill::Toast, false),
            (310.0, 40.0, crate::state::Pill::Alarm, false),
            (40.0, 40.0, crate::state::Pill::Idle, true),
            (40.0, 48.0, crate::state::Pill::Media, true),
            (40.0, 92.0, crate::state::Pill::Media, true),
        ] {
            check(w, h, Island::Pill, pill, col);
        }
        check(220.0, 40.0, Island::Status, crate::state::Pill::Idle, false);
        check(40.0, 150.0, Island::Status, crate::state::Pill::Idle, true);
        // On a ringing horizontal alarm the dot moves to the left away from the accent Stop button.
        let alarm_dot = super::unseen_dot_rect(rect(0.0, 0.0, 310.0, 40.0), Island::Pill, &crate::state::Pill::Alarm, false);
        assert!(alarm_dot.cx() < 30.0);
    }

    #[test]
    fn unseen_text_uses_correct_plurals_and_translation() {
        assert_eq!(super::unseen_text(1), "1 new notification");
        assert_eq!(super::unseen_text(3), "3 new notifications");
        assert!(smooth_core::i18n::known("Dot for new notifications"));
    }

    #[test]
    fn gpu_bar_text_handles_modes_missing_heat_missing_card_and_hot_warn() {
        use smooth_core::config::GpuShows;
        use smooth_platform::gpu::Gpu;
        const GB: u64 = 1 << 30;
        let card = Gpu { name: "RTX".into(), load: 0.42, used: (2.8 * GB as f64) as u64, total: 8 * GB, heat: Some(68.0) };
        let hot = Gpu { heat: Some(85.0), ..card.clone() };
        let warm = Gpu { heat: Some(84.9), ..card.clone() };
        let no_heat = Gpu { heat: None, ..card.clone() };

        assert_eq!(super::gpu_bar_text(GpuShows::Both, Some(&card)), super::GpuBarText { load: Some("42%".into()), heat: Some("68°C".into()), hot: false });
        assert_eq!(super::gpu_bar_text(GpuShows::Load, Some(&card)), super::GpuBarText { load: Some("42%".into()), heat: None, hot: false });
        assert_eq!(super::gpu_bar_text(GpuShows::Heat, Some(&card)), super::GpuBarText { load: None, heat: Some("68°C".into()), hot: false });

        assert!(super::gpu_bar_text(GpuShows::Both, Some(&hot)).hot);
        assert!(super::gpu_bar_text(GpuShows::Load, Some(&hot)).hot);
        assert!(super::gpu_bar_text(GpuShows::Heat, Some(&hot)).hot);
        assert!(!super::gpu_bar_text(GpuShows::Both, Some(&warm)).hot);

        // Without temperature, all modes fall back to load alone.
        for mode in GpuShows::ALL {
            assert_eq!(super::gpu_bar_text(*mode, Some(&no_heat)), super::GpuBarText { load: Some("42%".into()), heat: None, hot: false });
        }

        // Without a card, show a dash rather than zeros, and a clear detail string.
        for mode in GpuShows::ALL {
            assert_eq!(super::gpu_bar_text(*mode, None), super::GpuBarText { load: Some("—".into()), heat: None, hot: false });
        }
        assert_eq!(super::gpu_detail(None), smooth_core::i18n::tr("No graphics card"));
        let expected_mem = if smooth_core::i18n::russian() { "2,8 из 8,0 GB" } else { "2.8 of 8.0 GB" };
        assert_eq!(super::gpu_memory_text(card.used, card.total), expected_mem);
        assert_eq!(super::gpu_detail(Some(&no_heat)), format!("42% · {expected_mem}"));
        assert_eq!(super::gpu_detail(Some(&card)), format!("42% · {expected_mem} · 68°C"));
    }

    #[test]
    fn gpu_island_size_stays_steady_across_digits_and_hot_threshold() {
        use smooth_core::config::{Edge, GpuShows, Island};
        use smooth_platform::gpu::Gpu;
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = crate::state::State::new(Default::default(), look);
        let ctx = crate::ui::Ctx { apps: 4, monitor: 1, w: 1920.0, h: 1080.0, zoom: 1.0 };

        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            st.cfg.bar.edge = edge;
            for mode in [GpuShows::Load, GpuShows::Heat, GpuShows::Both] {
                st.cfg.bar.gpu = mode;
                let mut first = None;
                for (load, heat) in [(0.0, 24.0), (0.05, 42.0), (0.42, 68.0), (0.88, 85.0), (0.99, 99.0), (1.0, 100.0)] {
                    st.gpu = Some(Gpu { name: "GPU".into(), load, used: 0, total: 0, heat: Some(heat) });
                    let sz = super::size(&st, &sh, ctx, Island::Gpu);
                    if let Some(prev) = first {
                        assert_eq!(sz, prev, "size jumped for {edge:?} {mode:?} at load={load} heat={heat}");
                    } else {
                        first = Some(sz);
                    }
                }
            }
            // Load mode with no card keeps the exact same size as with a card.
            st.cfg.bar.gpu = GpuShows::Load;
            st.gpu = Some(Gpu { name: "GPU".into(), load: 0.42, used: 0, total: 0, heat: None });
            let with_card = super::size(&st, &sh, ctx, Island::Gpu);
            st.gpu = None;
            let without_card = super::size(&st, &sh, ctx, Island::Gpu);
            assert_eq!(with_card, without_card, "no-card size differs on {edge:?}");
        }
    }
}
