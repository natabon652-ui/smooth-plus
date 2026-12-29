//! The first run: three short questions and nothing else.
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{Edge, Lang, Theme};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use std::rc::Rc;

pub const SIZE: (f32, f32) = (520.0, 400.0);

/// Where the main button of a step leads, and Enter with it.
pub fn next(trial: bool, step: u8) -> Act {
    match step {
        0 if trial => Act::EnableFull,
        0 | 1 => Act::Open(What::Welcome(step + 1)),
        _ if trial => Act::EnableFull,
        _ => Act::Close,
    }
}

pub fn draw(ui: &mut Ui, step: u8) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(34.0, 30.0);
    let mut foot = a.cut_bottom(40.0);
    if st.trial && step == 0 {
        mark(ui, rect(a.x, a.y, 44.0, 44.0));
        languages(ui, a);
        a.cut_top(60.0);
        ui.text(&tr("Try {} first").replace("{}", smooth_core::NAME), a.cut_top(36.0), 25.0, 600, c.text);
        a.cut_top(6.0);
        let h = ui.para(tr("The bar is open beside the usual Windows taskbar — look around safely before switching."), a, 14.0, c.dim);
        a.cut_top(h + 18.0);
        for (gl, t) in [
            (g::SCREEN, tr("The Windows taskbar stays visible")),
            (g::KEYBOARD, tr("Win, Alt+Tab and Win+V keys are not taken")),
            (g::POWER, tr("Autostart is off — nothing is changed in Windows")),
        ] {
            let mut r = a.cut_top(30.0);
            ui.p.icon(gl, r.cut_left(20.0), 15.0, c.accent);
            r.cut_left(12.0);
            ui.text(t, r, 13.5, 400, c.text);
        }
        let quit_lbl = tr("Quit");
        let quit_w = ui.p.measure(quit_lbl, 13.0, 600).ceil() + 28.0;
        ui.button(foot.cut_left(quit_w), None, quit_lbl, Kind::Normal, Act::Quit);
        let full_lbl = tr("Enable fully");
        let full_w = ui.p.measure(full_lbl, 13.0, 600).ceil() + 30.0;
        ui.button(foot.cut_right(full_w), None, full_lbl, Kind::Primary, Act::EnableFull);
        foot.cut_right(8.0);
        let look_lbl = tr("Look around");
        let look_w = ui.p.measure(look_lbl, 13.0, 600).ceil() + 24.0;
        ui.button(foot.cut_right(look_w), None, look_lbl, Kind::Quiet, Act::Close);
        return;
    }
    for i in 0..3u8 {
        let on = i == step;
        ui.p.fill(rect(foot.x + i as f32 * 14.0 + if i > step { 14.0 } else { 0.0 }, foot.cy() - 3.5, if on { 21.0 } else { 7.0 }, 7.0), 3.5, if on { c.accent } else { c.track });
    }
    let go = tr(if step < 2 { "Continue" } else if st.trial { "Enable fully" } else { "Start" });
    let main = foot.cut_right((ui.p.measure(go, 13.0, 600).ceil() + 30.0).max(140.0));
    match step {
        0 => {
            mark(ui, rect(a.x, a.y, 44.0, 44.0));
            languages(ui, a);
            a.cut_top(62.0);
            ui.text(&format!("{} {}", tr("This is"), smooth_core::NAME), a.cut_top(36.0), 26.0, 600, c.text);
            a.cut_top(6.0);
            let h = ui.para(tr("A floating bar instead of the taskbar, and one pill in the middle that turns into whatever you need: music, search, notes, a timer."), a, 14.0, c.dim);
            a.cut_top(h + 20.0);
            for (gl, t) in [
                (g::KEYBOARD, tr("The Windows key opens Start and search")),
                (g::SHIELD, tr("No account, no tracking, everything stays on this PC")),
                (g::RESTART, tr("Quit at any time and your taskbar comes back")),
            ] {
                let mut r = a.cut_top(30.0);
                ui.p.icon(gl, r.cut_left(20.0), 15.0, c.accent);
                r.cut_left(12.0);
                ui.text(t, r, 13.5, 400, c.text);
            }
            ui.button(main, None, go, Kind::Primary, next(st.trial, step));
        }
        1 => {
            head(ui, &mut a, tr("How should it look?"), tr("You can change all of this later in settings."));
            ui.text(tr("Theme"), a.cut_top(26.0), 12.5, 600, c.dim);
            let t = st.cfg.look.theme;
            let set = |t: Theme| Act::Set(Rc::new(move |c| c.look.theme = t));
            ui.segments(
                a.cut_top(42.0),
                &[(tr("Dark").into(), t == Theme::Dark, set(Theme::Dark)), (tr("Light").into(), t == Theme::Light, set(Theme::Light)), (tr("Like Windows").into(), t == Theme::Auto, set(Theme::Auto))],
            );
            a.cut_top(14.0);
            ui.text(tr("Place on the screen"), a.cut_top(26.0), 12.5, 600, c.dim);
            let e = st.cfg.bar.edge;
            let set = |e: Edge| Act::Set(Rc::new(move |c| c.bar.edge = e));
            let edges = [(tr("Bottom"), Edge::Bottom), (tr("Top"), Edge::Top), (tr("Left"), Edge::Left), (tr("Right"), Edge::Right)];
            ui.segments(a.cut_top(42.0), &edges.map(|(label, edge)| (label.into(), e == edge, set(edge))));
            ui.button(foot.cut_right(110.0).inset(6.0, 0.0), None, tr("Back"), Kind::Quiet, Act::Open(What::Welcome(0)));
            ui.button(main, None, go, Kind::Primary, next(st.trial, step));
        }
        _ => {
            head(ui, &mut a, tr("How deep should it go?"), tr("Everything here can be undone with one click."));
            let g = &st.cfg.general;
            type Row<'a> = (&'a str, &'a str, bool, Act);
            let rows: [Row; 3] = [
                (tr("Replace the taskbar"), tr("The Windows taskbar hides while this runs"), g.replace_taskbar, Act::Set(Rc::new(|c| c.general.replace_taskbar ^= true))),
                (tr("Windows key and Alt+Tab"), tr("Open Start and the window switcher from here"), g.win_key && g.alt_tab, {
                    let on = !(g.win_key && g.alt_tab);
                    Act::Set(Rc::new(move |c| (c.general.win_key, c.general.alt_tab) = (on, on)))
                }),
                (tr("Start with Windows"), tr("Be there right after signing in"), st.autostart, Act::Autostart(!st.autostart)),
            ];
            for (t, s, on, act) in rows {
                let r = a.cut_top(60.0).inset(0.0, 4.0);
                ui.card(r);
                let pad = 16.0;
                let q = r.inset(pad, 0.0);
                ui.text(t, rect(q.x, q.y + 7.0, q.w - 60.0, 20.0), 13.5, 600, c.text);
                ui.text(s, rect(q.x, q.y + 27.0, q.w - 60.0, 18.0), 12.0, 400, c.dim);
                ui.toggle(r, pad, 16.0, on, t, act);
            }
            ui.button(foot.cut_right(110.0).inset(6.0, 0.0), None, tr("Back"), Kind::Quiet, Act::Open(What::Welcome(1)));
            ui.button(main, None, go, Kind::Primary, next(st.trial, step));
        }
    }
}
/// Each in its own words, for whoever cannot read the one that is on.
fn languages(ui: &mut Ui, a: Rect) {
    let ru = smooth_core::i18n::russian();
    let set = |l: Lang| Act::Set(Rc::new(move |c| c.general.language = l));
    ui.segments(rect(a.right() - 196.0, a.y + 4.0, 196.0, 36.0), &[("Русский".into(), ru, set(Lang::Ru)), ("English".into(), !ru, set(Lang::En))]);
}
fn head(ui: &mut Ui, a: &mut Rect, title: &str, sub: &str) {
    ui.text(title, a.cut_top(36.0), 24.0, 600, ui.c.text);
    ui.text(sub, a.cut_top(24.0), 13.5, 400, ui.c.dim);
    a.cut_top(18.0);
}
/// The mark of the app.
pub fn mark(ui: &Ui, r: Rect) {
    crate::ui::logo(&ui.p, &ui.c, r, r.w * 0.46);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_launch_skips_when_config_exists_and_shows_try_first_when_fresh() {
        let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("smooth-try-first-{id}"));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("config.toml");

        assert!(crate::app::is_first_launch(&cfg, false, false), "fresh profile enters Try first");
        assert!(!crate::app::is_first_launch(&cfg, true, false), "explicit --try does not force first_launch");
        assert!(!crate::app::is_first_launch(&cfg, false, true), "hands_off skips first_launch");

        // Existing user updating already has config.toml -> must NEVER trigger Try first.
        std::fs::write(&cfg, "[general]\n").unwrap();
        assert!(!crate::app::is_first_launch(&cfg, false, false), "existing config.toml skips Try first");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn try_first_welcome_offers_enable_fully_and_quit() {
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
        let mut st = State::new(Default::default(), look);
        st.trial = true;
        st.first_launch = true;
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0, zoom: 1.0 };
        let gfx = smooth_compose::Gfx::new().unwrap();
        let spots = |step| {
            let mut out = Out::default();
            let _ = gfx.offscreen(SIZE.0 as u32, SIZE.1 as u32, 1.0, |p| {
                let mut ui = Ui::new(p, &st, ctx);
                draw(&mut ui, step);
                out = ui.out;
            }).unwrap();
            out
        };
        let out = spots(0);
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::EnableFull)));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Quit)));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Close)));
        for (name, lang) in [("Русский", Lang::Ru), ("English", Lang::En)] {
            let spot = out.spots.iter().find(|s| s.label == name).expect(name);
            let Act::Set(change) = &spot.act else { panic!("{name}") };
            let mut cfg = smooth_core::config::Config::default();
            change(&mut cfg);
            assert!(cfg.general.language == lang);
        }
        // The questions follow, and only the last one turns the bar on.
        let out = spots(1);
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Open(What::Welcome(2)))));
        assert!(!out.spots.iter().any(|s| matches!(s.act, Act::EnableFull)));
        let out = spots(2);
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::EnableFull)));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Autostart(true))));
        assert!(!out.spots.iter().any(|s| matches!(s.act, Act::Close)));
    }
}
