//! Quick settings: what the status island grows into.
use super::bar::{battery_glyph, net_glyph, percent, volume_glyph};
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::power::Mode;
use std::rc::Rc;

const W: f32 = 384.0;
const PAD: f32 = 16.0;
const TRAY_COLS: usize = 8;
const DEVICES_ROW: f32 = 34.0;
const DEVICES_GAP: f32 = 8.0;

pub fn device_glyph(kind: smooth_core::devices::Kind) -> char {
    use smooth_core::devices::Kind as K;
    match kind {
        K::Gamepad => g::GAMEPAD,
        K::Mouse => g::MOUSE,
        K::Keyboard => g::KEYBOARD,
        K::Headphones => g::HEADPHONES,
        K::Other => g::DEVICE,
    }
}

pub fn level_text(level: smooth_core::devices::Level) -> String {
    use smooth_core::devices::Level as L;
    match level {
        L::Percent(p) => format!("{p}%"),
        L::Empty => tr("Empty").into(),
        L::Low => tr("Low").into(),
        L::Medium => tr("Medium").into(),
        L::Full => tr("Full").into(),
    }
}

fn devices_list(st: &State) -> &[smooth_core::devices::Device] {
    if st.cfg.bar.device_battery { &st.devices } else { &[] }
}

fn tray(st: &State) -> Vec<usize> {
    st.tray.iter().enumerate().filter(|(_, i)| i.available()).map(|(i, _)| i).collect()
}

fn tray_label(st: &State, i: usize) -> String {
    let tip = &st.tray[i].tip;
    if tip.is_empty() {
        tr("App in the background").to_string()
    } else {
        tip.replace(['\r', '\n'], " ")
    }
}

pub(super) fn toggle_pin(key: String) -> Act {
    Act::Set(Rc::new(move |cfg| cfg.bar.toggle_tray_pin(&key)))
}

pub(super) fn tray_icon(ui: &mut Ui, i: usize, q: Rect) {
    let tip = tray_label(ui.st, i);
    let s = ui.spot(q, &tip, 11.0, Act::Tray(i));
    s.alt = Act::TrayMenu(i);
    s.tip = Some(tip);
    ui.picture(&tray_face(ui.st, ui.c.dark, i), q.center(16.0, 16.0));
}
/// The icon, or the same in a shade that is to be seen on this glass.
fn tray_face(st: &State, dark: bool, i: usize) -> IconRef {
    let other = format!("tray:{i}:{}", if dark { "light" } else { "dark" });
    let there = st.icons.borrow().contains_key(&other);
    IconRef::File(if there { other } else { format!("tray:{i}") })
}
fn brightness(st: &State, ctx: Ctx) -> Option<&smooth_platform::power::Screen> {
    st.screens.iter().find(|s| s.monitor == ctx.monitor)
}

#[test]
fn brightness_never_controls_a_different_screen() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0, zoom: 1.0 };
    st.screens.push(smooth_platform::power::Screen { monitor: 2, level: 0.5 });
    assert!(brightness(&st, ctx).is_none());
    st.screens.push(smooth_platform::power::Screen { monitor: 1, level: 0.3 });
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
}

#[test]
fn wifi_scan_button_hides_when_scanning_or_unavailable() {
    use windows::Win32::System::WinRT::*;
    let _ = unsafe { RoInitialize(RO_INIT_SINGLETHREADED) };
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })
    };
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0, zoom: 1.0 };
    let gfx = smooth_compose::Gfx::new().unwrap();
    let probe = |st: &State| {
        let mut out = Out::default();
        let _ = gfx.offscreen(384, 440, 1.0, |p| {
            let mut ui = Ui::new(p, st, ctx);
            wifi(&mut ui, rect(0.0, 0.0, 352.0, 408.0));
            out = ui.out;
        }).unwrap();
        out
    };
    st.net.wifi = Some(true);
    st.net.networks.push(smooth_platform::net::Wifi { ssid: "Home".into(), signal: 80, secure: true, known: true, connected: true, ..Default::default() });
    let idle = probe(&st);
    assert!(idle.spots.iter().any(|s| matches!(s.act, Act::WifiScan)));
    st.net.scanning = true;
    let busy = probe(&st);
    assert!(!busy.spots.iter().any(|s| matches!(s.act, Act::WifiScan)));
    assert!(busy.body.unwrap().0.y > idle.body.unwrap().0.y, "scanning banner reserves space above the list");
    st.net.wifi = Some(false);
    let off = probe(&st);
    assert!(!off.spots.iter().any(|s| matches!(s.act, Act::WifiScan)));
}

fn tiles_height(st: &State) -> f32 {
    let rows = st.cfg.bar.quick_tiles.len().div_ceil(4);
    let normal = if rows == 0 { 0.0 } else { rows as f32 * 66.0 + (rows - 1) as f32 * 8.0 + 12.0 };
    if st.mixer { normal.max(152.0) } else { normal }
}

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    let h = match q {
        Quick::Main => {
            let sliders = 1.0 + brightness(st, ctx).is_some() as u8 as f32;
            let n = tray(st).len().div_ceil(TRAY_COLS) as f32;
            let devs = if devices_list(st).is_empty() { 0.0 } else { DEVICES_ROW + DEVICES_GAP };
            PAD * 2.0 + 2.0 * 62.0 + 8.0 + 12.0 + sliders * 48.0 + tiles_height(st) + if n > 0.0 { 28.0 + n * 42.0 + 8.0 } else { 0.0 } + devs + 36.0
        }
        Quick::Wifi | Quick::Bluetooth => 440.0,
        Quick::Tray => (PAD * 2.0 + 48.0 + tray(st).len().max(1) as f32 * 46.0).min(500.0),
        Quick::Sound => (PAD * 2.0 + 48.0 + 28.0 + st.sound.devices.len() as f32 * 44.0 + 44.0 + session_height(st)).min(620.0),
        Quick::Power => PAD * 2.0 + 48.0 + if st.battery.is_some() { 76.0 } else { 0.0 } + if st.mode.is_some() { 28.0 + 40.0 + 12.0 } else { 0.0 } + 28.0 + st.plans.len() as f32 * 42.0 + 44.0,
    };
    (W, h.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui, q: Quick) {
    let a = ui.p.area().inset(PAD, PAD);
    match q {
        Quick::Main => main(ui, a),
        Quick::Tray => {
            let mut a = a;
            head(ui, &mut a, tr("Show on the bar"), None);
            let n = tray(ui.st).len();
            if n == 0 {
                ui.center(tr("No tray icons"), a, 13.0, 400, ui.c.dim);
            } else {
                ui.out.body = Some((a, n as f32 * 46.0));
            }
        }
        Quick::Wifi => wifi(ui, a),
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Sound => {
            let mut a = a;
            head(ui, &mut a, tr("Sound"), None);
            let st = ui.st;
            ui.out.body = Some((a, 28.0 + st.sound.devices.len() as f32 * 44.0 + 44.0 + session_height(st)));
        }
        Quick::Power => power(ui, a),
    }
}

fn head(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>) {
    let mut h = a.cut_top(36.0);
    a.cut_top(12.0);
    ui.icon_button(h.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Open(What::Quick(Quick::Main)));
    h.cut_left(8.0);
    if let Some((on, act)) = switch {
        ui.toggle(h.cut_right(46.0), 0.0, 12.0, on, title, act).glow = None;
    }
    ui.text(title, h, 15.0, 600, ui.c.text);
}

/// A wide tile: the left part switches, the arrow leads further.
#[allow(clippy::too_many_arguments)]
fn wide(ui: &mut Ui, r: Rect, glyph: char, title: &str, sub: &str, on: bool, act: Act, more: Option<Act>) {
    let c = ui.c;
    ui.p.fill(r, 17.0, if on { c.accent.alpha(0.24) } else { c.card });
    let s = ui.spot(r, &format!("{title}: {sub}"), 17.0, act);
    s.role = Role::Toggle(on);
    let mut a = r.inset(11.0, 0.0);
    let i = a.cut_left(36.0).center(36.0, 36.0);
    ui.p.circle(i.cx(), i.cy(), 18.0, if on { c.accent } else { c.track });
    ui.p.icon(glyph, i, 16.0, if on { c.on_accent } else { c.text });
    a.cut_left(10.0);
    if let Some(m) = more {
        // A round button of its own, so that its light never lies on the text.
        let b = rect(r.right() - 38.0, r.cy() - 15.0, 30.0, 30.0);
        ui.p.circle(b.cx(), b.cy(), 15.0, c.track);
        ui.p.icon(g::RIGHT, b, 11.0, c.text);
        ui.icon_spot(b, &format!("{title}: {}", tr("more")), 15.0, m);
        a.w = b.x - 4.0 - a.x;
    }
    ui.text(title, rect(a.x, a.cy() - 18.0, a.w, 18.0), 13.0, 600, c.text);
    ui.text(sub, rect(a.x, a.cy() + 1.0, a.w, 16.0), 11.5, 400, c.dim);
}

fn small(ui: &mut Ui, r: Rect, glyph: char, label: &str, on: Option<bool>, act: Act) {
    let c = ui.c;
    if matches!(act, Act::None) {
        ui.p.fill(r, 15.0, c.card.alpha(c.card.a * 0.6));
        ui.p.icon(glyph, rect(r.x, r.y + 9.0, r.w, 24.0), 17.0, c.dim.alpha(c.dim.a * 0.45));
        return ui.center(label, rect(r.x + 3.0, r.bottom() - 25.0, r.w - 6.0, 16.0), 10.8, 400, c.dim.alpha(c.dim.a * 0.45));
    }
    let lit = on == Some(true);
    ui.p.fill(r, 15.0, if lit { c.accent } else { c.card });
    ui.p.icon(glyph, rect(r.x, r.y + 9.0, r.w, 24.0), 17.0, if lit { c.on_accent } else { c.text });
    ui.center(label, rect(r.x + 3.0, r.bottom() - 25.0, r.w - 6.0, 16.0), 10.8, 400, if lit { c.on_accent } else { c.dim });
    let s = ui.spot(r, label, 15.0, act);
    if let Some(v) = on {
        s.role = Role::Toggle(v);
    }
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Efficiency => tr("Efficiency"),
        Mode::Balanced => tr("Balanced"),
        Mode::Performance => tr("Performance"),
    }
}

fn main(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let n = &st.net;
    let row = a.cut_top(62.0).columns(2, 8.0);
    let name = if n.name.is_empty() { tr("Not connected") } else { &n.name };
    match n.wifi {
        Some(on) if n.wireless || n.name.is_empty() => {
            wide(ui, row[0], if on { net_glyph(st) } else { g::WIFI[0] }, "Wi-Fi", if on { name } else { tr("Off") }, on, Act::Wifi(!on), Some(Act::Open(What::Quick(Quick::Wifi))))
        }
        w => wide(
            ui,
            row[0],
            net_glyph(st),
            tr("Network"),
            name,
            n.online,
            if w.is_some() { Act::Open(What::Quick(Quick::Wifi)) } else { Act::Url("ms-settings:network".into()) },
            w.map(|_| Act::Open(What::Quick(Quick::Wifi))),
        ),
    }
    let bt = n.bluetooth.unwrap_or(false);
    let sub = match n.devices.iter().find(|d| d.connected) {
        _ if n.bluetooth.is_none() => tr("Not available"),
        _ if !bt => tr("Off"),
        Some(d) => &d.name,
        None => tr("On"),
    };
    wide(ui, row[1], g::BLUETOOTH, "Bluetooth", sub, bt, Act::Bluetooth(!bt), n.bluetooth.map(|_| Act::Open(What::Quick(Quick::Bluetooth))));
    a.cut_top(8.0);
    let row = a.cut_top(62.0).columns(2, 8.0);
    let out = st.sound.devices.iter().find(|d| d.id == st.sound.device);
    wide(
        ui,
        row[0],
        if out.is_some_and(|d| d.headphones) { g::HEADPHONES } else { g::SPEAKER },
        tr("Sound"),
        out.map_or(tr("No output"), |d| &d.name),
        !st.sound.muted && out.is_some(),
        Act::Mute,
        Some(Act::Open(What::Quick(Quick::Sound))),
    );
    let plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
    let saver = st.battery.is_some_and(|b| b.saver) || st.mode == Some(Mode::Efficiency);
    wide(ui, row[1], if saver { g::LEAF } else { g::SPEED }, tr("Power"), plan, saver, Act::Open(What::Quick(Quick::Power)), Some(Act::Open(What::Quick(Quick::Power))));
    a.cut_top(12.0);
    if let Some(s) = brightness(st, ui.ctx) {
        ui.level(a.cut_top(38.0), s.level, false, g::SUN, &percent(s.level), tr("Brightness"), Slide::Brightness(s.monitor));
        a.cut_top(10.0);
    }
    let mut volume = a.cut_top(38.0);
    let button = volume.cut_right(38.0);
    volume.cut_right(6.0);
    volume_slider(ui, volume);
    a.cut_top(10.0);

    let label = tr("Volume mixer");
    let toggle = ui.icon_button(button, if st.mixer { g::UP } else { g::DOWN }, label, Act::Mixer);
    toggle.role = Role::Toggle(st.mixer);
    toggle.tip = Some(label.into());

    // Use the tile area so the volume control and the tray stay under the pointer.
    let th = tiles_height(st);
    if th > 0.0 {
        let mut tiles = a.cut_top(th);
        if st.mixer {
            ui.text(label, tiles.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            tiles.cut_bottom(12.0);
            ui.out.body = Some((tiles, session_height(st)));
        } else {
            shortcuts(ui, tiles);
        }
    }
    let icons = tray(st);
    if !icons.is_empty() {
        let mut heading = a.cut_top(28.0).inset(4.0, 0.0);
        let label = tr("Pin icons");
        let width = ui.p.measure(label, 13.0, 600) + 40.0;
        ui.button(heading.cut_right(width), Some(g::PIN), label, Kind::Normal, Act::Open(What::Quick(Quick::Tray)));
        ui.text(tr("In the background"), heading, 12.5, 600, c.dim);
        for row in icons.chunks(TRAY_COLS) {
            for (i, r) in row.iter().zip(a.cut_top(42.0).columns(TRAY_COLS, 0.0)) {
                tray_icon(ui, *i, r.center(38.0, 38.0));
            }
        }
        a.cut_top(8.0);
    }
    if !devices_list(st).is_empty() {
        devices_strip(ui, a.cut_top(DEVICES_ROW));
        a.cut_top(DEVICES_GAP);
    }
    let mut foot = a.cut_top(36.0);
    ui.icon_button(foot.cut_right(36.0), g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power)));
    ui.icon_button(foot.cut_right(36.0), g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into()))
        .tip = Some(tr("Windows settings").into());
    ui.icon_button(foot.cut_right(36.0), g::LOCK, tr("Lock"), st.session_act(Session::Lock));
    if let Some(b) = &st.battery {
        ui.p.icon(battery_glyph(b), foot.cut_left(24.0), 18.0, c.text);
        foot.cut_left(6.0);
        let left = b.minutes.map(|m| format!(" · {}", smooth_core::date::span(m as i64 * 60))).unwrap_or_default();
        ui.text(&format!("{}%{left}", b.percent), foot, 12.5, 400, c.dim);
    } else if let Some(m) = st.in_use.microphone.first() {
        ui.p.icon(g::MIC, foot.cut_left(20.0), 14.0, c.warn);
        foot.cut_left(6.0);
        ui.text(&format!("{} {}", st.app_name(m), tr("is listening")), foot, 12.5, 400, c.dim);
    }
}

fn shortcuts(ui: &mut Ui, mut a: Rect) {
    use smooth_core::config::QuickTile as Q;
    let (st, c) = (ui.st, ui.c);
    let focus = st.timer.as_ref().is_some_and(|t| t.focus);
    let look = st.look_on(ui.ctx.monitor);
    let theme_act = if look.design.dark(false) {
        // There is nothing to change on glass that is always dark.
        Act::None
    } else {
        let next = if c.dark { smooth_core::config::Theme::Light } else { smooth_core::config::Theme::Dark };
        let key = st.screen_key(ui.ctx.monitor).to_string();
        let name = st.monitor_info(ui.ctx.monitor).map(|m| m.label.clone()).unwrap_or_default();
        let own = st.cfg.bar.per_screen && st.cfg.screen(&key).is_some_and(|s| s.theme.is_some() || s.preset.is_some());
        if own {
            Act::Set(Rc::new(move |c| c.edit_screen(&key, &name, |s| s.theme = Some(next))))
        } else {
            Act::Set(Rc::new(move |c| c.look.theme = next))
        }
    };
    let tile_spec = |q: Q| -> (char, &'static str, Option<bool>, Act) {
        match q {
            Q::Quiet => (g::BELL, tr("Quiet"), Some(st.cfg.alerts.do_not_disturb), Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true))),
            Q::Focus => (g::FOCUS, tr("Focus"), Some(focus), if focus { Act::TimerStop } else { Act::Focus }),
            Q::Theme => (g::BRUSH, if c.dark { tr("Dark") } else { tr("Light") }, Some(c.dark), theme_act.clone()),
            Q::Screenshot => (g::PICTURE, tr("Screenshot"), None, Act::Url("ms-screenclip:".into())),
            Q::ColorPicker => (g::PICKER, tr("Colour picker"), None, Act::ColorPicker),
            Q::NightLight => (g::NIGHT, tr("Night light"), None, Act::Url("ms-settings:nightlight".into())),
            Q::Cast => (g::CAST, tr("Cast"), None, Act::Url("ms-settings-connectabledevices:devicediscovery".into())),
            Q::Accessibility => (g::ACCESS, tr("Accessibility"), None, Act::Url("ms-settings:easeofaccess".into())),
            Q::Notes => (g::NOTE, tr("Notes"), None, Act::Open(What::Notes)),
            Q::Clipboard => (g::STASH, tr("Clipboard"), None, Act::Open(What::Clips)),
            Q::Desktop => (g::SCREEN, tr("Desktop"), Some(!st.desktop.is_empty()), Act::ShowDesktop),
            Q::Lock => (g::LOCK, tr("Lock"), None, st.session_act(Session::Lock)),
            Q::Sleep => (g::MOON, tr("Sleep"), None, st.session_act(Session::Sleep)),
            Q::TaskManager => (g::SPEED, tr("Task Manager"), None, Act::Url("taskmgr.exe".into())),
            Q::Display => (g::SUN, tr("Display"), None, Act::Url("ms-settings:display".into())),
            Q::Airplane => (g::GLOBE, tr("Airplane mode"), None, Act::Url("ms-settings:network-airplanemode".into())),
            Q::BarLock => (if st.cfg.bar.locked { g::UNPIN } else { g::PIN }, tr("Lock the bar"), Some(st.cfg.bar.locked), Act::Set(Rc::new(|c| c.bar.locked ^= true))),
            Q::Calculator => (g::CALC, tr("Calculator"), None, Act::Url("calc.exe".into())),
            Q::Settings => (g::SETTINGS, tr("Settings"), None, Act::Url("ms-settings:".into())),
            Q::BarSettings => (g::SLIDERS, tr("Bar settings"), None, Act::Open(What::Settings(Page::General))),
        }
    };
    let tiles = &st.cfg.bar.quick_tiles;
    for chunk in tiles.chunks(4) {
        let row = a.cut_top(66.0).columns(4, 8.0);
        for (&tile, r) in chunk.iter().zip(row) {
            let (gl, l, on, act) = tile_spec(tile);
            small(ui, r, gl, l, on, act);
        }
        a.cut_top(8.0);
    }
}

fn device_detail(d: &smooth_core::devices::Device) -> String {
    let lvl = level_text(d.level);
    if d.charging {
        format!("{} · {} · {}", d.name, lvl, tr("Charging"))
    } else {
        format!("{} · {}", d.name, lvl)
    }
}

fn devices_strip(ui: &mut Ui, mut r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let all = devices_list(st);
    if all.is_empty() {
        return;
    }
    const GAP: f32 = 5.0;
    let shown = all.len().min(3);
    let extra = all.len().saturating_sub(shown);
    let overflow = if extra > 0 {
        let badge = r.cut_right(32.0);
        r.cut_right(GAP);
        Some(badge)
    } else {
        None
    };

    let items: Vec<(String, String, f32, f32)> = all[..shown]
        .iter()
        .map(|d| {
            let name = smooth_core::devices::short_name(&d.name);
            let lvl = level_text(d.level);
            let nw = ui.p.measure(&name, 11.0, 400).ceil().min(140.0);
            let lw = ui.p.measure(&lvl, 11.0, 600).ceil() + 2.0;
            // Fixed chrome per chip: padding (12) + icon (14) + icon gap (4) + level gap (3) + level text.
            let fixed = 33.0 + lw;
            (name, lvl, fixed, nw)
        })
        .collect();

    let total_gap = GAP * shown.saturating_sub(1) as f32;
    let avail = (r.w - total_gap).max(1.0);
    let fixed_sum: f32 = items.iter().map(|i| i.2).sum();
    let name_sum: f32 = items.iter().map(|i| i.3).sum::<f32>().max(1.0);
    let name_room = (avail - fixed_sum).max(0.0);
    let mut x = r.x;

    for (idx, (d, (name, lvl, fixed, nw))) in all[..shown].iter().zip(items).enumerate() {
        let w = if idx + 1 == shown {
            (r.right() - x).max(1.0)
        } else if fixed_sum >= avail {
            (avail * fixed / fixed_sum.max(1.0)).floor()
        } else {
            (fixed + name_room * nw / name_sum).floor()
        };
        let chip = rect(x, r.y, w, r.h);
        x += w + GAP;

        let low = d.level.is_low() && !d.charging;
        let fill = if low { c.bad.alpha(0.18) } else { c.card };
        let tint = if low { c.bad } else if d.charging { c.good } else { c.dim };
        ui.p.fill(chip, 11.0, fill);
        let tip = device_detail(d);
        let act = if d.source == smooth_core::devices::Source::Bluetooth {
            Act::Open(What::Quick(Quick::Bluetooth))
        } else {
            Act::Url("ms-settings:bluetooth".into())
        };
        let s = ui.spot(chip, &tip, 11.0, act);
        s.tip = Some(tip);

        let mut inner = chip.inset(6.0, 0.0);
        ui.p.icon(device_glyph(d.kind), inner.cut_left(14.0), 13.0, tint);
        inner.cut_left(4.0);
        let lw = (ui.p.measure(&lvl, 11.0, 600).ceil() + 2.0).min(inner.w);
        ui.right(&lvl, inner.cut_right(lw), 11.0, 600, tint);
        inner.cut_right(3.0);
        if inner.w > 8.0 {
            ui.text(&name, inner, 11.0, 400, c.text);
        }
    }

    if let Some(badge) = overflow {
        ui.p.fill(badge, 11.0, c.card);
        let label = format!("+{extra}");
        ui.center(&label, badge, 11.5, 600, c.dim);
        let tip = all[shown..].iter().map(device_detail).collect::<Vec<_>>().join(" · ");
        let s = ui.spot(badge, &tip, 11.0, Act::Open(What::Quick(Quick::Bluetooth)));
        s.tip = Some(tip);
    }
}

fn wifi(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let on = st.net.wifi.unwrap_or(false);
    let scanning = on && !st.net.blocked && st.net.scanning;
    head(ui, &mut a, "Wi-Fi", st.net.wifi.map(|on| (on, Act::Wifi(!on))));
    let foot = a.cut_bottom(36.0);
    if on && !st.net.blocked {
        let cols = foot.columns(2, 8.0);
        if scanning {
            let r = cols[0];
            let q = (r.h / 2.0).min(14.0);
            ui.p.fill(r, q, c.accent.alpha(0.16));
            ui.p.stroke(r, q, 1.0, c.accent.alpha(0.42));
            let label = tr("Scanning…");
            let w = 18.0 + ui.p.measure(label, 13.0, 600);
            let x = r.cx() - w / 2.0;
            ui.p.icon(g::RESTART, rect(x, r.y, 14.0, r.h), 13.0, c.accent);
            ui.text(label, rect(x + 18.0, r.y, w - 18.0, r.h), 13.0, 600, c.accent);
        } else {
            ui.button(cols[0], Some(g::RESTART), tr("Scan again"), Kind::Normal, Act::WifiScan);
        }
        ui.button(cols[1], None, tr("Network settings"), Kind::Normal, Act::Url("ms-settings:network-wifi".into()));
    } else {
        ui.button(foot, None, tr("Network settings"), Kind::Normal, Act::Url("ms-settings:network-wifi".into()));
    }
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::WIFI[0], tr("Wi-Fi is off"), "");
    } else if st.net.blocked {
        ui.empty(rect(a.x, a.y, a.w, a.h - 40.0), g::PLACE, tr("Windows hides the network list"), tr("Allow location access for desktop apps"));
        ui.button(rect(a.cx() - 90.0, a.bottom() - 110.0, 180.0, 34.0), None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-location".into()));
    } else if st.net.networks.is_empty() {
        ui.empty(a, g::WIFI[4], if scanning { tr("Looking for networks…") } else { tr("No networks found") }, "");
    } else {
        if scanning {
            let bar = a.cut_top(28.0);
            a.cut_top(6.0);
            ui.p.fill(bar, 10.0, c.accent.alpha(0.14));
            let mut inner = bar.inset(10.0, 0.0);
            ui.p.icon(g::WIFI[4], inner.cut_left(18.0), 13.0, c.accent);
            inner.cut_left(6.0);
            ui.text(tr("Looking for networks…"), inner, 12.0, 600, c.accent);
        }
        let ask = st.wifi_ask.is_some() as u8 as f32 * 46.0;
        ui.out.body = Some((a, st.net.networks.len() as f32 * 48.0 + ask));
    }
}

fn bluetooth(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.bluetooth.unwrap_or(false);
    head(ui, &mut a, "Bluetooth", st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on))));
    let foot = a.cut_bottom(36.0);
    ui.button(foot, Some(g::ADD), tr("Devices"), Kind::Normal, Act::Url("ms-settings:bluetooth".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::BLUETOOTH, tr("Bluetooth is off"), "");
    } else if st.net.devices.is_empty() {
        ui.empty(a, g::BLUETOOTH, tr("No paired devices"), "");
    } else {
        ui.out.body = Some((a, st.net.devices.len() as f32 * 48.0));
    }
}

fn power(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, tr("Power"), None);
    if let Some(b) = &st.battery {
        let mut r = a.cut_top(64.0);
        a.cut_top(12.0);
        ui.card(r);
        r = r.inset(16.0, 0.0);
        let ring = r.cut_left(44.0);
        let col = if b.percent <= 15 && !b.plugged { c.bad } else { c.good };
        ui.p.ring(ring.cx(), ring.cy(), 18.0, 4.5, b.percent as f32 / 100.0, col, c.track);
        r.cut_left(12.0);
        ui.text(&format!("{}%", b.percent), rect(r.x, r.cy() - 21.0, r.w, 22.0), 17.0, 600, c.text);
        let sub = if b.charging {
            tr("Charging").to_string()
        } else if b.plugged {
            tr("Plugged in").to_string()
        } else {
            b.minutes.map_or(tr("On battery").to_string(), |m| format!("{} {}", smooth_core::date::span(m as i64 * 60), tr("left")))
        };
        ui.text(&sub, rect(r.x, r.cy() + 2.0, r.w, 18.0), 12.5, 400, c.dim);
    }
    if let Some(m) = st.mode {
        ui.text(tr("Mode"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(40.0), &items);
        a.cut_top(12.0);
    }
    ui.text(tr("Plan"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    for p in &st.plans {
        let r = a.cut_top(42.0).inset(0.0, 2.0);
        choice(ui, r, &p.name, p.active, Act::Plan(p.id));
    }
    a.cut_top(8.0);
    ui.button(a.cut_top(36.0), None, tr("Power settings"), Kind::Normal, Act::Url("ms-settings:powersleep".into()));
}

fn choice(ui: &mut Ui, r: Rect, label: &str, on: bool, act: Act) {
    let c = ui.c;
    ui.p.fill(r, 12.0, if on { c.accent.alpha(0.22) } else { c.card });
    let mut a = r.inset(14.0, 0.0);
    if on {
        ui.p.icon(g::CHECK, a.cut_right(20.0), 13.0, c.accent);
    }
    ui.text(label, a, 13.0, if on { 600 } else { 400 }, c.text);
    ui.spot(r, label, 12.0, act).role = Role::Radio(on);
}

pub fn body(ui: &mut Ui, q: Quick) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    match q {
        Quick::Tray => {
            for i in tray(st) {
                let r = a.cut_top(46.0).inset(0.0, 2.0);
                let key = st.tray[i].pin_key.clone();
                let label = tray_label(st, i);
                let on = st.cfg.bar.tray_pins.contains(&key);
                ui.p.fill(r, 13.0, c.card);
                ui.toggle(r, 12.0, 13.0, on, &label, toggle_pin(key));
                let mut row = r.inset(12.0, 0.0);
                ui.picture(&tray_face(st, c.dark, i), row.cut_left(22.0).center(16.0, 16.0));
                row.cut_left(10.0);
                row.cut_right(54.0);
                ui.text(&label, row, 13.0, 500, c.text);
            }
        }
        Quick::Wifi => {
            for w in &st.net.networks {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let ask = w.secure && !w.known;
                ui.spot(r, &w.ssid, 12.0, if w.connected { Act::Disconnect } else { Act::Connect(w.ssid.clone(), ask) }).role = Role::Radio(w.connected);
                let mut r = r.inset(12.0, 0.0);
                ui.p.icon(g::WIFI[(w.signal as usize / 25).clamp(1, 4)], r.cut_left(20.0), 16.0, if w.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                if w.secure {
                    ui.p.icon(g::LOCK, r.cut_right(18.0), 11.0, c.faint);
                }
                if w.connected {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                    ui.text(tr("Connected"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
                } else if st.net.failed.as_deref() == Some(&w.ssid) {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 400, c.text);
                    ui.text(tr("Could not connect"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.warn);
                } else {
                    ui.text(&w.ssid, r, 13.0, 400, c.text);
                }
                if st.wifi_ask.as_deref() == Some(&w.ssid) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    ui.button(f.cut_right(90.0), None, tr("Connect"), Kind::Primary, Act::Submit(Field::WifiPassword));
                    f.cut_right(8.0);
                    ui.field(f, Field::WifiPassword, tr("Password"), Some(g::KEY), 13.0);
                }
            }
        }
        Quick::Bluetooth => {
            use smooth_platform::net::BtLink;
            for (idx, d) in st.net.devices.iter().enumerate() {
                let row = a.cut_top(48.0).inset(0.0, 2.0);
                let status = match d.link {
                    Some(BtLink::Connecting(_)) => tr("Connecting…"),
                    Some(BtLink::Disconnecting(_)) => tr("Disconnecting…"),
                    Some(BtLink::Removing(_)) => tr("Removing…"),
                    Some(BtLink::RemoveFailed) => tr("Could not remove"),
                    Some(BtLink::Failed) if d.connected => tr("Could not disconnect"),
                    Some(BtLink::Failed) if smooth_core::i18n::russian() => tr("Could not connect device"),
                    Some(BtLink::Failed) => tr("Could not connect"),
                    None if d.connected => tr("Connected"),
                    None => tr("Paired"),
                };
                let warn = matches!(d.link, Some(BtLink::Failed | BtLink::RemoveFailed));
                if !d.id.is_empty() {
                    if d.audio {
                        let act = if d.clickable() { Act::BluetoothAudio(d.id.clone(), !d.connected) } else { Act::None };
                        let s = ui.spot(row, &d.name, 12.0, act);
                        s.role = Role::Toggle(d.connected);
                        s.detail = status.into();
                        s.alt = Act::Open(What::Menu(Menu::Bluetooth(d.id.clone())));
                        s.tip = Some(if !d.clickable() {
                            status.into()
                        } else if d.connected {
                            tr("Disconnect").into()
                        } else if d.link == Some(BtLink::Failed) {
                            format!("{} · {}", tr("Connect"), tr("Take earbuds out of the case or power on. A phone may be using them."))
                        } else {
                            tr("Connect").into()
                        });
                    } else {
                        let s = ui.spot(row, &d.name, 12.0, Act::None);
                        s.glow = None;
                        s.detail = status.into();
                        s.alt = Act::Open(What::Menu(Menu::Bluetooth(d.id.clone())));
                    }
                }
                let key = if d.id.is_empty() {
                    format!("bt-row:anon:{idx}:{}", d.name)
                } else {
                    format!("bt-row:{}", d.id)
                };
                ui.out.sprites.push(Sprite {
                    key,
                    r: row,
                    draw: Drawn::BluetoothRow {
                        name: d.name.clone(),
                        status: status.into(),
                        connected: d.connected,
                        warn,
                        battery: d.battery,
                    },
                    magnify: false,
                });
            }
        }
        Quick::Sound => {
            ui.text(tr("Play through"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            let list = a.cut_top(outputs_height(st));
            outputs(ui, list);
            a.cut_top(12.0);
            ui.text(tr("Apps"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            a.cut_top(4.0);
            sessions(ui, a);
        }
        Quick::Main if st.mixer => sessions(ui, a),
        _ => {}
    }
}

/// The volume of the computer.
pub(super) fn volume_slider(ui: &mut Ui, r: Rect) {
    let (st, s) = (ui.st, &ui.st.sound);
    ui.level(r, s.volume, s.muted, volume_glyph(st), &volume_says(st), tr("Volume"), Slide::Volume);
}
pub(super) fn volume_says(st: &State) -> String {
    if st.sound.muted {
        tr("Muted").into()
    } else {
        percent(st.sound.volume)
    }
}

/// What there is to play through.
pub(super) fn outputs_height(st: &State) -> f32 {
    st.sound.devices.len() as f32 * 44.0
}
pub(super) fn outputs(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    for d in &st.sound.devices {
        let r = a.cut_top(44.0).inset(0.0, 2.0);
        choice(ui, r, &d.name, d.id == st.sound.device, Act::Output(d.id.clone()));
    }
}

pub(super) fn session_height(st: &State) -> f32 {
    st.sound.sessions.len().max(1) as f32 * 56.0
}

pub(super) fn sessions(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    if st.sound.sessions.is_empty() {
        ui.text(tr("Nothing is playing"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.faint);
    }
    for (n, s) in st.sound.sessions.iter().enumerate() {
        let mut r = a.cut_top(56.0).inset(4.0, 2.0);
        let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
        let i = r.cut_left(32.0).center(30.0, 30.0);
        ui.speaker(&s.exe, s.muted, i);
        ui.icon_spot(i, &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }), 9.0, Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
        r.cut_left(12.0);
        let mut top = r.cut_top(24.0);
        ui.right(&if s.muted { tr("Muted").to_string() } else { percent(s.volume) }, top.cut_right(64.0), 11.5, 400, c.dim);
        ui.text(&name, top, 12.5, 600, c.text);
        let line = r.cut_top(18.0);
        // It belongs to the row, not to the program: when they change places, it must not run after its name.
        let v = if s.muted { 0.0 } else { s.volume };
        ui.line(rect(line.x, line.cy() - 3.0, line.w, 6.0), s.volume, s.muted, true, &format!("app {n}"));
        let s = ui.spot(line, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
        s.role = Role::Slider;
        s.glow = None;
        s.value = v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixer_keeps_volume_and_tray_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0, zoom: 1.0 };
        let closed = size(&st, ctx, Quick::Main);
        st.mixer = true;
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 56.0);
        st.sound.sessions = vec![smooth_platform::audio::Session { exe: String::new(), volume: 0.5, muted: false, playing: true }; 10];
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 560.0);
    }

    #[test]
    fn custom_quick_tiles_resize_panel_and_render_selected_actions() {
        use smooth_core::config::QuickTile as Q;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: true, accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0, zoom: 1.0 };
        let two_rows = size(&st, ctx, Quick::Main).1;
        st.cfg.bar.quick_tiles = vec![Q::Quiet, Q::Clipboard, Q::Desktop, Q::Calculator];
        let one_row = size(&st, ctx, Quick::Main).1;
        assert!(one_row < two_rows, "fewer tiles make Quick settings more compact");
        st.cfg.bar.quick_tiles.clear();
        let zero_rows = size(&st, ctx, Quick::Main).1;
        assert!(zero_rows < one_row, "removing all tiles collapses the shortcut grid");
    }

    #[test]
    fn device_glyph_distinguishes_all_four_kinds() {
        use smooth_core::devices::Kind as K;
        let glyphs = [
            device_glyph(K::Gamepad),
            device_glyph(K::Mouse),
            device_glyph(K::Headphones),
            device_glyph(K::Other),
        ];
        assert_eq!(glyphs, [g::GAMEPAD, g::MOUSE, g::HEADPHONES, g::DEVICE]);
        let unique: std::collections::HashSet<char> = glyphs.into_iter().collect();
        assert_eq!(unique.len(), 4);
    }

    #[test]
    fn device_glyph_also_distinguishes_keyboard() {
        use smooth_core::devices::Kind as K;
        assert_eq!(device_glyph(K::Keyboard), g::KEYBOARD);
        let unique: std::collections::HashSet<char> = [K::Gamepad, K::Mouse, K::Keyboard, K::Headphones, K::Other]
            .into_iter()
            .map(device_glyph)
            .collect();
        assert_eq!(unique.len(), 5);
    }

    #[test]
    fn device_battery_row_resizes_quick_main_and_respects_setting() {
        use smooth_core::devices::{Device, Kind, Level, Source};
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0, zoom: 1.0 };
        let base = size(&st, ctx, Quick::Main).1;

        st.devices.push(Device {
            id: "xbox".into(),
            name: "Xbox Wireless Controller".into(),
            kind: Kind::Gamepad,
            level: Level::Medium,
            charging: false,
            source: Source::XInput,
        });
        let with_row = size(&st, ctx, Quick::Main).1;
        assert_eq!(with_row, base + DEVICES_ROW + DEVICES_GAP);

        // Turning off the setting hides the row and restores the exact original height.
        st.cfg.bar.device_battery = false;
        assert_eq!(size(&st, ctx, Quick::Main).1, base);
    }
}
