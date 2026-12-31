//! Data-driven visual themes ("skins") for the Settings window.
//! Window chrome, controls and previews all use the same tokens.

mod scene;
pub use scene::{halo_text, SceneKey, Previews};

use smooth_compose::{Painter, Align, TextStyle};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::SettingsSkin;
use smooth_core::design::{Finish, Slope};
use smooth_core::{rect, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchStyle {
    Capsule,
    DayNight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderStyle {
    TrackKnob,
    Ring,
    ThickBar,
    Dotted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabsStyle {
    CapsuleWell,
    Outline,
    Framed,
    Underline { page: bool },
    Chips { gap: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavMark {
    IconAccent,
    Inverted,
    RoundBadge,
    FramedActive,
    SideStroke,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowButtons {
    TrafficDots,
    Glyphs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackdropKind {
    Frosted,
    SkyScene,
    SeaScene,
    TopGlow,
    ConsoleScene,
    Plain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rows {
    Grouped,
    Tiles,
    Bare,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    pub kind: SettingsSkin,
    pub window: Palette,
    pub sidebar: Palette,
    pub round: f32,
    pub shadow: bool,
    pub translucent: bool,

    // Window & sidebar chrome
    pub window_radius: f32,
    pub nav_radius: f32,
    pub nav_row_radius: f32,
    pub nav_row_height: f32,
    pub nav_weight: u16,
    pub nav_selected_weight: u16,
    pub nav_icon_accent: bool,
    pub nav_plate: Color,
    pub nav_plate_shadow: bool,
    pub nav_mark: NavMark,
    pub nav_selected: Color,
    pub nav_dim: bool,
    pub header_line: bool,
    pub tabs_back_plate: bool,
    pub support_has_bg: bool,
    pub window_buttons: WindowButtons,
    pub backdrop: BackdropKind,

    // Cards, dividers, headings, text fields, buttons
    pub card_fill: Color,
    pub card_radius: f32,
    pub card_stroke: Option<Color>,
    pub rows: Rows,
    pub row_hover_radius: f32,
    pub fold_fill: Option<Color>,
    pub line: Color,
    pub title_weight: u16,
    pub dotted_title: bool,
    pub section: Color,
    pub section_weight: u16,
    pub fold_stroke: Option<Color>,
    pub field_fill: Color,
    pub field_radius: f32,
    pub btn_fill: Color,
    pub btn_text: Color,
    pub btn_rim: Option<Color>,
    pub btn_shadow: bool,
    pub btn_radius: f32,

    // Segmented tabs & controls
    pub tabs_style: TabsStyle,
    pub tab_well: Color,
    pub tab_plate: Color,
    pub tab_text: Color,
    pub page_tabs: Option<(Color, Color, Color)>,
    pub page_tabs_style: Option<TabsStyle>,
    pub tab_focus: Color,
    pub tab_well_radius: Option<f32>,
    pub tab_rim: Option<Color>,
    pub tab_shadow: bool,
    pub tab_radius: f32,
    pub tab_selected_weight: u16,

    // Switch
    pub switch_style: SwitchStyle,
    pub switch_w: f32,
    pub switch_area_h: f32,
    pub switch_track_h: f32,
    pub switch_track_r: f32,
    pub switch_thumb_w: f32,
    pub switch_thumb_h: f32,
    pub switch_thumb_r: f32,
    pub switch_off: Color,
    pub switch_on: Color,
    pub switch_inset: f32,
    pub switch_thumb: Color,
    pub switch_thumb_on: Option<Color>,

    // Slider
    pub slider_style: SliderStyle,
    pub slider_track_h: f32,
    pub slider_knob_w: f32,
    pub slider_knob_h: f32,
    pub slider_knob_r: f32,
    pub slider_track: Color,
    pub slider_fill: Option<Color>,
    pub slider_knob: Color,
    pub slider_halo: Option<Color>,
}

impl Skin {
    /// Base corner radius passed to `Painter` / `shared.corner` (which apply `round` once).
    pub fn rad(&self, r: f32) -> f32 {
        r.max(0.0)
    }

    /// Capsule-clamped corner radius passed to `Painter` / `shared.corner`.
    pub fn cap(&self, max_r: f32, h: f32) -> f32 {
        self.rad(max_r).min(h * 0.5)
    }

    pub fn switch_size(&self) -> (f32, f32) {
        (self.switch_w, self.switch_area_h)
    }

    /// Proportional `(track_h, thumb_w, thumb_h, pad_x)` for any switch bounding box `r`.
    /// Equals the exact Frosted metrics for `60x31` and scales down cleanly for compact tile toggles.
    pub fn switch_metrics(&self, r: Rect) -> (f32, f32, f32, f32) {
        let s = (r.w / self.switch_w).min(r.h / self.switch_area_h).min(1.0);
        let track_h = self.switch_track_h * s;
        let thumb_w = (self.switch_thumb_w * s).min(r.w * 0.68);
        let thumb_h = self.switch_thumb_h * s;
        let pad_x = ((track_h - thumb_h) * 0.5).max(1.5) + self.switch_inset * s;
        (track_h, thumb_w, thumb_h, pad_x)
    }

    /// Plate / hover / bloom rectangle inside a sidebar navigation row.
    /// Keeps the plate near `nav_row_height` (50 px on standard screens),
    /// scaling proportionally downwards on compact screens so two-line names fit.
    pub fn nav_plate_rect(&self, spot: Rect) -> Rect {
        let base_pitch = 68.0_f32;
        let max_h = (spot.h - 2.0).max(1.0);
        let target = if spot.h >= base_pitch - 6.0 {
            self.nav_row_height
        } else {
            (self.nav_row_height * (spot.h / base_pitch)).max((spot.h - 6.0).min(self.nav_row_height))
        };
        let h = target.min(max_h);
        rect(spot.x, spot.y + (spot.h - h) * 0.5, spot.w, h)
    }

    /// Exact x centre of a knob slider, matching pointer input mapping in `input.rs`.
    pub fn slider_knob_center(&self, r: Rect, v: f32) -> f32 {
        let v = v.clamp(0.0, 1.0);
        r.x + r.h * 0.5 + (r.w - r.h).max(0.0) * v
    }

    pub fn drop_shadow(&self) -> Color {
        // It would show through the clear plates of the dark look and make the chosen one darker.
        if !self.shadow || self.window.dark {
            return Color::BLACK.alpha(0.0);
        }
        Color::BLACK.alpha(0.14)
    }
}

/// Keeps owner/wallpaper accent legible against Frosted surfaces while preserving its hue.
fn legible_accent(accent: Color, dark: bool) -> Color {
    let ref_bg = if dark { rgb(0x282b31) } else { rgb(0xf4f6f9) };
    if accent.contrast(ref_bg) >= 3.2 {
        return accent;
    }
    let (h, s, l) = accent.hsl();
    let target_l = if dark { l.clamp(0.56, 0.72) } else { l.clamp(0.34, 0.48) };
    let mut out = Color::from_hsl(h, s.max(0.45), target_l);
    for _ in 0..8 {
        if out.contrast(ref_bg) >= 3.2 {
            break;
        }
        let (_, cs, cl) = out.hsl();
        let next_l = if dark { (cl + 0.04).min(0.82) } else { (cl - 0.04).max(0.24) };
        out = Color::from_hsl(h, cs, next_l);
    }
    out
}

fn flat_finish(rim: Color, vivid: f32) -> Finish {
    Finish {
        sheen: Slope::new([0.0, 0.2, 0.4, 0.6, 0.8, 1.0].map(|t| (t, Color::WHITE.alpha(0.0))), (0.0, 1.0)),
        rim: Slope::new([0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0].map(|t| (t, rim)), (0.0, 1.0)),
        bevel: None,
        drift: None,
        vivid,
    }
}

fn on_accent_for(accent: Color) -> Color {
    let dark_ink = rgb(0x14161a);
    if accent.contrast(dark_ink) > accent.contrast(Color::WHITE) {
        dark_ink
    } else {
        Color::WHITE
    }
}

fn round_accent_ink(accent: Color) -> Color {
    if Color::WHITE.contrast(accent) >= 3.0 { Color::WHITE } else { rgb(0x14161a) }
}

/// Opacity shift from `look.tint` (default `0.62`, range `0.30..=0.95`),
/// returning the exact sample alpha at default tint and respecting `floor` for legibility.
fn tint_alpha(sample: f32, floor: f32, ceil: f32, tint: f32) -> f32 {
    let shift = (tint.clamp(0.30, 0.95) - 0.62) * 0.16;
    (sample + shift).clamp(floor, ceil)
}

fn frosted(
    kind: SettingsSkin,
    dark: bool,
    accent: Color,
    tint: f32,
    translucent: bool,
    round: f32,
    shadow: bool,
) -> Skin {
    let acc = legible_accent(accent, dark);
    let on_acc = on_accent_for(acc);

    // Base tokens from `.v16` / `.light .v16`.
    // Dark sidebar alpha is raised minimally from 0x8c (0.549) to 0.69 (floor 0.67) so
    // dim and title text stay >= 3.0:1 / >= 4.5:1 even over a pure white blurred backdrop.
    let (win_base, win_alpha, side_base, side_alpha, win_solid, side_solid) = if dark {
        (
            rgb(0x1e2126),
            if translucent { tint_alpha(201.0 / 255.0, 0.72, 0.94, tint) } else { 1.0 },
            rgb(0x1e2126),
            if translucent { tint_alpha(0.69, 0.67, 0.90, tint) } else { 1.0 },
            rgb(0x1e2126),
            rgb(0x181b20),
        )
    } else {
        (
            rgb(0xfafbfc),
            if translucent { tint_alpha(214.0 / 255.0, 0.78, 0.96, tint) } else { 1.0 },
            rgb(0xf4f7f9),
            if translucent { tint_alpha(153.0 / 255.0, 0.56, 0.86, tint) } else { 1.0 },
            rgb(0xf3f5f8),
            rgb(0xe9edf2),
        )
    };

    let win_tint = if translucent { win_base.alpha(win_alpha) } else { win_solid };
    let side_tint = if translucent { side_base.alpha(side_alpha) } else { side_solid };

    let rim = if dark {
        if translucent { Color::WHITE.alpha(0.22) } else { Color::WHITE.alpha(0.12) }
    } else if translucent {
        Color::WHITE
    } else {
        Color::BLACK.alpha(0.09)
    };
    let finish = flat_finish(rim, if translucent { 1.7 } else { 1.0 });

    let (text, dim, faint, card, track, well, raised, glow, line) = if dark {
        (
            Color::WHITE.alpha(0.95),
            Color::WHITE.alpha(0.60),
            Color::WHITE.alpha(0.42),
            Color::WHITE.alpha(0.06),
            Color::WHITE.alpha(0.18),
            Color::WHITE.alpha(0.08),
            Color::WHITE.alpha(0.14),
            Color::WHITE.alpha(0.08),
            Color::WHITE.alpha(0.08),
        )
    } else {
        (
            Color::BLACK.alpha(0.87),
            Color::BLACK.alpha(0.55),
            Color::BLACK.alpha(0.38),
            Color::WHITE.alpha(if translucent { 0.56 } else { 0.82 }),
            Color::BLACK.alpha(0.11),
            Color::BLACK.alpha(0.05),
            Color::WHITE,
            Color::BLACK.alpha(0.05),
            Color::BLACK.alpha(0.07),
        )
    };

    let (good, warn, bad) = if dark {
        (rgb(0x4ade80), rgb(0xfbbf24), rgb(0xf87171))
    } else {
        (rgb(0x16a34a), rgb(0xb45309), rgb(0xdc2626))
    };

    let make_pal = |tint_col: Color, solid_col: Color| Palette {
        dark,
        text,
        dim,
        faint,
        card,
        track,
        well,
        raised,
        glow,
        line,
        accent: acc,
        on_accent: on_acc,
        tint: (tint_col, tint_col),
        solid: solid_col,
        rim,
        finish: finish.clone(),
        good,
        warn,
        bad,
    };

    let window = make_pal(win_tint, win_solid);
    let sidebar = make_pal(side_tint, side_solid);

    let segon = if dark { Color::WHITE.alpha(0.22) } else { Color::WHITE };
    let btn_text = if dark { Color::WHITE } else { rgb(0x1d1d1f) };
    let btn_rim = Some(if dark { Color::WHITE.alpha(0.14) } else { Color::BLACK.alpha(0.13) });
    let tab_rim = Some(if dark { Color::WHITE.alpha(0.22) } else { Color::BLACK.alpha(0.06) });

    Skin {
        kind,
        window,
        sidebar,
        round,
        shadow,
        translucent,
        window_radius: 24.0,
        nav_radius: 24.0,
        nav_row_radius: 14.0,
        nav_row_height: 50.0,
        nav_weight: 500,
        nav_selected_weight: 600,
        nav_icon_accent: true,
        nav_plate: segon,
        nav_plate_shadow: true,
        nav_mark: NavMark::IconAccent,
        nav_selected: text,
        nav_dim: false,
        header_line: false,
        tabs_back_plate: false,
        support_has_bg: false,
        window_buttons: WindowButtons::TrafficDots,
        backdrop: BackdropKind::Frosted,
        card_fill: card,
        card_radius: 18.0,
        card_stroke: None,
        rows: Rows::Grouped,
        row_hover_radius: 12.0,
        fold_fill: None,
        line,
        title_weight: 700,
        dotted_title: false,
        section: dim,
        section_weight: 600,
        fold_stroke: None,
        field_fill: well,
        field_radius: 19.0,
        btn_fill: raised,
        btn_text,
        btn_rim,
        btn_shadow: true,
        btn_radius: 20.0,
        tabs_style: TabsStyle::CapsuleWell,
        tab_well: well,
        tab_plate: segon,
        tab_text: text,
        page_tabs: None,
        page_tabs_style: None,
        tab_focus: acc,
        tab_well_radius: None,
        tab_rim,
        tab_shadow: true,
        tab_radius: 20.0,
        tab_selected_weight: 650,
        switch_style: SwitchStyle::Capsule,
        switch_w: 60.0,
        switch_area_h: 31.0,
        switch_track_h: 27.0,
        switch_track_r: 14.0,
        switch_thumb_w: 34.0,
        switch_thumb_h: 22.0,
        switch_thumb_r: 11.0,
        switch_off: track,
        switch_on: acc,
        switch_inset: 0.0,
        switch_thumb: Color::WHITE,
        switch_thumb_on: None,
        slider_style: SliderStyle::TrackKnob,
        slider_track_h: 4.0,
        slider_knob_w: 28.0,
        slider_knob_h: 18.0,
        slider_knob_r: 9.0,
        slider_track: track,
        slider_fill: None,
        slider_knob: Color::WHITE,
        slider_halo: None,
    }
}

impl Skin {
    fn themed(&mut self) {
        use SettingsSkin::*;
        let dark = self.window.dark;
        let tone = |night, day| rgb(if dark { night } else { day });
        let white = Color::WHITE;
        let owner = self.window.accent;
        let (bg, text, dim, line, well, card, track, acc, radius) = match self.kind {
            Sky => (
                tone(0x1b2c4a, 0x3f86c9), white, white.alpha(if dark { 0.90 } else { 0.92 }),
                white.alpha(if dark { 0.15 } else { 0.22 }), tone(0x0b1730, 0x0f4a8a).alpha(0.38),
                tone(0x16264a, 0x1f62a8).alpha(if dark { 0.82 } else { 0.88 }), white.alpha(0.25), white, 22.0,
            ),
            Sea => (
                tone(0x14323f, 0xe6f0ee), tone(0xf4ecd8, 0x17394a), tone(0xb2c4c4, 0x456372),
                tone(0xf3eee0, 0x1f3036).alpha(if dark { 0.12 } else { 0.13 }),
                if dark { rgb(0x0a1f2b).alpha(0.6) } else { white.alpha(0.55) },
                if dark { rgb(0x0e2632).alpha(0.88) } else { white.alpha(0.82) },
                tone(0xf3eee0, 0x1f3036).alpha(if dark { 0.20 } else { 0.18 }),
                tone(0xf0a070, 0xe0634a), 22.0,
            ),
            Round => (
                tone(0x010102, 0xf1f1f3), tone(0xfafafc, 0x101012), tone(0x9b9ba1, 0x76767c),
                if dark { white.alpha(0.08) } else { Color::BLACK.alpha(0.06) },
                tone(0x17171a, 0xffffff), tone(0x17171a, 0xffffff), tone(0x3a3a40, 0xdcdce1),
                owner, 28.0,
            ),
            Dots => (
                tone(0, 0xf2f2f0), tone(0xffffff, 0), tone(0x8d8d8d, 0x666666),
                tone(0x262626, 0xd4d4d1), tone(0x1a1a1a, 0xe2e2df), tone(0, 0xf2f2f0),
                tone(0x333333, 0xc4c4c0), rgb(0xd71921), 24.0,
            ),
            Windows => (
                tone(0x202020, 0xf3f3f3), tone(0xffffff, 0x1a1a1a), tone(0xc0c0c0, 0x5f5f5f),
                white.alpha(0.0), tone(0x2d2d2d, 0xffffff), tone(0x2b2b2b, 0xfbfbfb),
                tone(0x9b9b9b, 0x8a8a8a), tone(0x60cdff, 0x005fb8), 9.0,
            ),
            Green => (
                tone(0x121212, 0xffffff), tone(0xffffff, 0x121212), tone(0xb8b8b8, 0x636363),
                white.alpha(0.0), tone(0x2a2a2a, 0xefefef), white.alpha(0.0),
                tone(0x4d4d4d, 0xd0d0d0), tone(0x1ed760, 0x14a848), 12.0,
            ),
            Console => (
                tone(0x0a1b4d, 0xeef1f6), tone(0xffffff, 0x13213f), tone(0xa9bbe6, 0x52607a),
                tone(0xffffff, 0x13213f).alpha(if dark { 0.11 } else { 0.10 }),
                tone(0xffffff, 0x13213f).alpha(if dark { 0.08 } else { 0.06 }), white.alpha(0.0),
                tone(0xffffff, 0x13213f).alpha(if dark { 0.22 } else { 0.17 }),
                tone(0x0a7cff, 0x0070d1), 20.0,
            ),
            Plain => (
                tone(0x1c1d1f, 0xf7f7f7), tone(0xf2f3f4, 0x171a20), tone(0x8f9399, 0x6d7178),
                white.alpha(0.0), tone(0x2b2d30, 0xe6e7e9), white.alpha(0.0),
                tone(0x2b2d30, 0xdcdde0), rgb(0x3e6ae1), 14.0,
            ),
            _ => return,
        };
        let on = if self.kind == Round { round_accent_ink(acc) } else { on_accent_for(acc) };
        let rim = text.alpha(0.0);
        self.window = Palette {
            text, dim, faint: dim, line, card, track, well, raised: well,
            glow: text.alpha(0.065), accent: acc, on_accent: on,
            tint: (bg, bg), solid: bg, rim, finish: flat_finish(rim, self.window.finish.vivid),
            ..self.window
        };
        self.sidebar = self.window;
        self.translucent = false;
        self.window_buttons = WindowButtons::Glyphs;
        self.backdrop = BackdropKind::Plain;
        self.window_radius = radius;
        self.nav_radius = radius;
        self.nav_row_height = 66.0;
        self.nav_row_radius = 13.0;
        self.nav_icon_accent = false;
        self.nav_plate_shadow = false;
        self.nav_plate = text;
        self.nav_selected = bg;
        self.nav_mark = NavMark::Inverted;
        self.line = line;
        self.section = dim;
        self.card_fill = card;
        self.field_fill = well;
        self.btn_fill = acc;
        self.btn_text = on;
        self.btn_rim = (!dark).then_some(Color::BLACK.alpha(0.15));
        self.tab_well = well;
        self.tab_plate = text;
        self.tab_text = bg;
        self.tab_focus = acc;
        self.tab_shadow = false;
        self.tab_rim = None;
        self.switch_off = track;
        self.switch_on = acc;
        self.slider_track = track;
        self.slider_knob = acc;
        let (thumb, knob) = match self.kind {
            Sky => {
                self.backdrop = BackdropKind::SkyScene;
                self.nav_plate = white.alpha(0.18);
                self.sidebar.glow = Color::BLACK.alpha(0.08);
                self.nav_selected = white;
                self.section = white.alpha(if dark { 0.94 } else { 0.96 });
                self.tab_plate = white.alpha(if dark { 0.27 } else { 0.22 });
                self.tab_text = white;
                self.btn_fill = white.alpha(if dark { 0.22 } else { 0.15 });
                self.btn_text = white;
                self.btn_shadow = false;
                self.btn_rim = None;
                self.switch_on = rgb(0x34c759);
                (34.0, 22.0)
            }
            Sea => {
                self.backdrop = BackdropKind::SeaScene;
                self.section = tone(0xf0b98d, 0x923922);
                if !dark {
                    self.window.dim = rgb(0x405e6d);
                }
                self.card_radius = 16.0;
                self.row_hover_radius = 10.0;
                self.switch_style = SwitchStyle::DayNight;
                self.switch_track_h = 31.0;
                self.switch_track_r = 16.0;
                self.switch_on = tone(0x4a6f8f, 0x8fb9c0);
                self.switch_thumb = tone(0xf7dfa6, 0xf6b73c);
                self.slider_halo = Some(bg);
                (24.0, 20.0)
            }
            Round => {
                self.nav_mark = NavMark::RoundBadge;
                self.nav_row_radius = 26.0;
                self.nav_plate = tone(0x26262b, 0xffffff);
                self.nav_selected = text;
                self.card_radius = 26.0;
                self.row_hover_radius = 20.0;
                self.section = tone(0x9b9ba1, 0x6c6c72);
                self.page_tabs = Some((card, acc, on));
                self.tab_well = tone(0x26262b, 0xededf0);
                self.tab_plate = tone(0x4a4a52, 0xffffff);
                self.tab_text = text;
                self.tab_rim = (!dark).then_some(Color::BLACK.alpha(0.08));
                self.tab_shadow = true;
                self.switch_inset = 4.0;
                self.slider_track_h = 6.0;
                (21.0, 22.0)
            }
            Dots => {
                self.dotted_title = true;
                self.header_line = true;
                self.nav_mark = NavMark::IconAccent;
                self.nav_row_radius = 33.0;
                self.btn_fill = text;
                self.btn_text = bg;
                self.card_radius = 20.0;
                self.row_hover_radius = 14.0;
                self.fold_stroke = Some(line);
                self.tabs_style = TabsStyle::Outline;
                self.tab_well = bg;
                self.switch_on = text;
                self.switch_track_h = 29.0;
                self.switch_track_r = 16.0;
                self.switch_thumb = acc;
                self.slider_style = SliderStyle::Dotted;
                self.slider_halo = Some(bg);
                self.slider_track_h = 8.0;
                (21.0, 14.0)
            }
            Windows => {
                let edge = tone(0x1a1a1a, 0xe4e4e4);
                self.rows = Rows::Tiles;
                self.card_radius = 5.0;
                self.row_hover_radius = 3.0;
                self.title_weight = 600;
                self.nav_row_height = 58.0;
                self.nav_row_radius = 5.0;
                self.nav_mark = NavMark::SideStroke;
                self.nav_plate = tone(0xffffff, 0x000000).alpha(if dark { 0.08 } else { 0.05 });
                self.nav_selected = text;
                self.field_radius = 5.0;
                self.btn_radius = 5.0;
                self.btn_text = tone(0x00293e, 0xffffff);
                self.tabs_style = TabsStyle::Underline { page: false };
                self.page_tabs_style = Some(TabsStyle::Underline { page: true });
                self.page_tabs = Some((white.alpha(0.0), white.alpha(0.0), text));
                self.tab_well = bg;
                self.tab_plate = if dark { white.alpha(0.10) } else { white };
                self.tab_text = text;
                self.tab_focus = acc;
                self.tab_radius = 4.0;
                self.tab_well_radius = Some(6.0);
                self.tab_shadow = !dark;
                self.tab_rim = None;
                self.line = edge;
                self.switch_track_h = 22.0;
                self.switch_track_r = 11.0;
                self.switch_inset = 8.0;
                self.switch_thumb = tone(0x003a57, 0xffffff);
                self.slider_style = SliderStyle::Ring;
                self.slider_knob = tone(0x454545, 0xffffff);
                (14.0, 20.0)
            }
            Green => {
                self.rows = Rows::Bare;
                self.backdrop = BackdropKind::TopGlow;
                self.title_weight = 800;
                self.section = text;
                self.section_weight = 800;
                self.card_radius = 8.0;
                self.row_hover_radius = 3.0;
                self.fold_fill = Some(well);
                self.nav_row_radius = 7.0;
                self.nav_weight = 650;
                self.nav_dim = true;
                self.nav_mark = NavMark::IconAccent;
                self.nav_plate = well;
                self.nav_selected = text;
                self.field_fill = tone(0, 0xffffff).alpha(if dark { 0.30 } else { 0.65 });
                self.btn_fill = rgb(0x1ed760);
                self.btn_text = Color::BLACK;
                self.btn_radius = 19.0;
                self.tabs_style = TabsStyle::Chips { gap: 5 };
                self.page_tabs_style = Some(TabsStyle::Chips { gap: 8 });
                self.page_tabs = Some((white.alpha(if dark { 0.12 } else { 0.58 }), text, bg));
                self.tab_radius = 16.0;
                self.switch_track_h = 25.0;
                self.switch_inset = 5.0;
                self.slider_knob = white;
                (19.0, 14.0)
            }
            Console => {
                let focus = tone(0xffffff, 0x0070d1);
                self.rows = Rows::Bare;
                self.backdrop = BackdropKind::ConsoleScene;
                self.title_weight = 300;
                self.section_weight = 450;
                self.card_radius = 14.0;
                self.row_hover_radius = 8.0;
                self.fold_fill = Some(well);
                self.nav_row_height = 58.0;
                self.nav_row_radius = 12.0;
                self.nav_weight = 400;
                self.nav_mark = NavMark::FramedActive;
                self.nav_plate = well;
                self.nav_selected = text;
                self.btn_fill = focus;
                self.btn_text = tone(0x0a1b4d, 0xffffff);
                self.btn_radius = 19.0;
                self.tabs_style = TabsStyle::Framed;
                self.page_tabs_style = Some(TabsStyle::CapsuleWell);
                self.page_tabs = Some((white.alpha(0.0), focus, self.btn_text));
                self.tab_focus = focus;
                self.tab_well = white.alpha(0.0);
                self.tab_plate = well;
                self.tab_text = text;
                self.tab_radius = 18.0;
                self.switch_inset = 3.0;
                self.slider_fill = Some(focus);
                self.slider_knob = white;
                (21.0, 20.0)
            }
            Plain => {
                self.rows = Rows::Bare;
                self.title_weight = 600;
                self.section_weight = 500;
                self.card_radius = 8.0;
                self.row_hover_radius = 3.0;
                self.fold_fill = Some(well);
                self.nav_row_radius = 7.0;
                self.nav_dim = true;
                self.nav_plate = well;
                self.nav_selected = text;
                self.field_radius = 7.0;
                self.btn_radius = 7.0;
                self.btn_text = white;
                self.tab_plate = tone(0x5a5d63, 0xffffff);
                self.tab_text = text;
                self.tab_radius = 5.0;
                self.tab_well_radius = Some(7.0);
                self.tab_shadow = !dark;
                self.switch_track_h = 29.0;
                self.switch_track_r = 15.0;
                self.switch_inset = 2.0;
                self.slider_style = SliderStyle::ThickBar;
                self.slider_track_h = 28.0;
                self.slider_knob = white;
                (23.0, 3.0)
            }
            _ => return,
        };
        self.switch_thumb_w = thumb;
        self.switch_thumb_h = if thumb == 34.0 { 22.0 } else { thumb };
        self.switch_thumb_r = self.switch_thumb_h / 2.0;
        self.slider_knob_w = knob;
        self.slider_knob_h = knob;
        self.slider_knob_r = knob / 2.0;
    }

    pub fn nav_ink(&self, on: bool) -> Color {
        if on { self.nav_selected } else if self.backdrop == BackdropKind::Frosted {
            self.sidebar.text.alpha(0.87)
        } else if self.nav_dim { self.sidebar.dim } else { self.sidebar.text }
    }

    pub fn draw_nav_plate(&self, p: &Painter, area: Rect, radius: f32) {
        p.fill(area, radius, self.nav_plate);
        match self.nav_mark {
            NavMark::SideStroke => {
                let miniature = area.h < 20.0;
                let (w, h) = if miniature { (1.5, 5.0) } else { (3.0, 22.0) };
                p.fill(rect(area.x, area.cy() - h * 0.5, w, h), w * 0.5, self.window.accent);
            }
            NavMark::FramedActive => {
                let width = if area.h < 20.0 { 0.8 } else { 2.0 };
                p.stroke(area.inset(width * 0.5, width * 0.5), radius, width, self.tab_focus);
            }
            _ => {}
        }
    }

    pub fn row_tile(&self, p: &Painter, area: Rect) {
        let tile = area.inset(0.0, 2.0);
        p.fill(tile, self.cap(self.card_radius, tile.h), self.card_fill);
    }

    pub fn draw_field(&self, p: &Painter, area: Rect, on: bool, accent: Color) {
        let radius = self.cap(self.field_radius, area.h);
        p.fill(area, radius, self.field_fill);
        if self.rows == Rows::Tiles {
            p.stroke(area.inset(0.5, 0.5), radius, 1.0, self.line);
            p.stroke(area.inset(0.75, 0.75), radius, 0.75, self.slider_track.alpha(0.25));
            let bottom = rect(area.x + radius, area.bottom() - 1.5, (area.w - 2.0 * radius).max(0.0), 1.5);
            p.fill(bottom, 0.75, self.slider_track.alpha(0.75));
        }
        if on {
            p.stroke(area, radius, 1.5, accent);
        }
    }

    fn badge(&self, i: usize) -> Option<Color> {
        const COLORS: [u32; 7] = [0x8a8f9b, 0x3d7dff, 0xe0569b, 0x00a99d, 0xff6a3d, 0x2fae4e, 0x8b62e8];
        (self.nav_mark == NavMark::RoundBadge).then(|| rgb(COLORS[i]))
    }

    fn icon_color(&self, on: bool) -> Color {
        let accent = self.nav_icon_accent || (on && self.nav_mark == NavMark::IconAccent);
        if accent { self.sidebar.accent } else { self.nav_ink(on) }
    }

    pub fn sample_icon(&self, p: &Painter, row: Rect, idx: usize) {
        let (r, ink) = match self.badge(idx) {
            Some(badge) => (3.5, badge),
            None => (1.8, self.icon_color(idx == 0)),
        };
        p.circle(row.x + 4.5, row.cy(), r, ink);
    }

    pub fn nav_icon(&self, p: &Painter, i: usize, glyph: char, area: Rect, size: f32, on: bool) {
        if let Some(color) = self.badge(i) {
            let r = (area.h * 0.42).min(if size < 19.0 { 14.0 } else { 16.0 });
            p.circle(area.cx(), area.cy(), r, color);
            p.icon(glyph, area, r, Color::WHITE);
        } else {
            p.icon(glyph, area, size, self.icon_color(on));
        }
    }

    pub fn window_controls(&self, p: &Painter, close: Rect, minimize: Rect) {
        match self.window_buttons {
            WindowButtons::TrafficDots => p.exactly(|p| {
                for (area, color) in [(close, 0xff5f57), (minimize, 0xfebc2e)] {
                    let dot = area.center(14.0, 14.0);
                    p.circle(dot.cx(), dot.cy(), 7.0, rgb(color));
                    p.stroke(dot, 7.0, 0.75, Color::BLACK.alpha(0.24));
                }
            }),
            WindowButtons::Glyphs => {
                p.icon(crate::ui::g::CLOSE, close, 15.0, self.window.text);
                p.fill(minimize.center(11.0, 1.5), 0.75, self.window.text);
            }
        }
    }
}

impl Skin {
    pub fn switch_base(&self, p: &Painter, area: Rect, on: bool) {
        let scale = (area.w / self.switch_w).min(area.h / self.switch_area_h).min(1.0);
        let track = area.center(area.w - self.switch_inset * 2.0 * scale, self.switch_metrics(area).0);
        p.fill(track, self.cap(self.switch_track_r, track.h), if on { self.switch_on } else { self.switch_off });
        if on && self.switch_style == SwitchStyle::DayNight {
            let ink = Color::WHITE.alpha(self.switch_on.a);
            if self.window.dark {
                for (x, y, a) in [(11.5, 10.5, 1.0), (20.5, 15.5, 0.73), (14.5, 21.5, 0.6)] {
                    p.circle(track.x + x*scale, track.y + y*scale, 1.5*scale, ink.alpha(ink.a*a));
                }
            } else {
                p.fill(rect(track.x + 8.0*scale, track.cy() - 1.5*scale, 16.0*scale, 6.0*scale), 3.0*scale, ink);
            }
        }
    }

    pub fn craters(&self, p: &Painter, thumb: Rect) {
        if self.switch_style == SwitchStyle::DayNight && self.window.dark {
            for (x, y, r) in [(0.33, 0.38, 3.0), (0.66, 0.62, 4.0), (0.62, 0.26, 2.0)] {
                p.circle(thumb.x + x*thumb.w, thumb.y + y*thumb.h, r*thumb.h/24.0, rgb(0xd9b56a).alpha(self.switch_thumb.a));
            }
        }
    }

    pub fn sample_switch(&self, p: &Painter, sw: Rect) {
        let fill = self.switch_thumb_on.unwrap_or(self.switch_thumb);
        if self.backdrop == BackdropKind::Frosted {
            p.fill(sw, 4.0, self.window.accent);
            p.fill(rect(sw.right() - 9.5, sw.cy() - 3.0, 8.5, 6.0), 3.0, fill);
        } else {
            self.switch_base(p, sw, true);
            let (_, w, h, _) = self.switch_metrics(sw);
            let thumb = rect(sw.right() - w - 1.0, sw.cy() - h*0.5, w, h);
            p.fill(thumb, h*0.5, fill);
            self.craters(p, thumb);
        }
    }

    pub fn sample_slider(&self, p: &Painter, sl: Rect) {
        let x = sl.x + sl.w * 0.62;
        if self.slider_style == SliderStyle::Dotted {
            for i in 0..7 {
                let t = sl.x + 1.0 + i as f32 * 4.0;
                p.circle(t, sl.cy(), 1.2, if t < x { self.window.text } else { self.slider_track });
            }
        } else {
            let track = if self.slider_style == SliderStyle::ThickBar { sl.center(sl.w, 7.0) } else { sl };
            p.fill(track, if track.h > sl.h { 2.0 } else { 1.2 }, self.slider_track);
            let fill = self.slider_fill.unwrap_or(self.window.accent);
            let full = rect(track.x, track.y, track.w * 0.62, track.h);
            if self.slider_style == SliderStyle::ThickBar {
                p.fill(full, 2.0, fill);
                p.fill(rect(x - 3.0, sl.cy() - 2.0, 1.0, 4.0), 0.5, self.slider_knob);
                return;
            }
            p.fill(full, 1.2, fill);
        }
        let w = if self.slider_knob_w == self.slider_knob_h { 5.2 } else { 9.0 };
        p.fill(rect(x - w*0.5, sl.cy() - 2.6, w, 5.2), 2.6, self.slider_knob);
        if self.slider_style == SliderStyle::Ring {
            p.circle(x, sl.cy(), 1.45, self.window.accent);
        }
    }

    pub fn sample_header(&self, p: &Painter, win: Rect, titles: &Titles) {
        if self.window_buttons == WindowButtons::TrafficDots {
            p.circle(win.right() - 11.0, win.y + 5.5, 1.6, rgb(0xfebc2e));
            p.circle(win.right() - 5.5, win.y + 5.5, 1.6, rgb(0xff5f57));
        }
        if self.dotted_title {
            let a = rect(win.x + 6.0, win.y + 3.0, win.w - 12.0, 11.0);
            titles.draw(p, self, smooth_core::i18n::tr(self.kind.label()), a, 11.0);
        }
        if self.rows != Rows::Grouped {
            let tabs = rect(win.x + 5.0, win.y + 5.0, win.w - 10.0, 9.0);
            let mut s = self.clone();
            if let Some((well, plate, ink)) = s.page_tabs {
                s.tab_well = well;
                s.tab_plate = plate;
                s.tab_text = ink;
                s.tabs_style = s.page_tabs_style.unwrap_or(s.tabs_style);
            }
            s.tab_shadow = false;
            s.tab_base(p, tabs, 3);
            let cells = tabs.inset(2.0, 1.0).columns(3, 3.0);
            for (i, &cell) in cells.iter().enumerate() {
                if i == 1 { s.draw_tab_plate(p, cell); }
                let dy = if matches!(s.tabs_style, TabsStyle::Underline { .. }) { -1.5 } else { 0.0 };
                p.fill(cell.center(cell.w * 0.6, 1.5).offset(0.0, dy), 0.75,
                    if i == 1 { s.tab_text } else { s.window.text });
            }
        }
    }
}

/// Sample the regular face once. At draw time only the dot grid scales.
#[derive(Default)]
pub struct Titles(std::cell::RefCell<std::collections::HashMap<(String, String), DotTitle>>);

struct DotTitle {
    points: Vec<(f32, f32)>,
    columns: f32,
    rows: f32,
}

impl DotTitle {
    fn sample(p: &Painter, name: &str) -> Self {
        let (w, h) = p.shared().measure(name, 13.0, 400, None);
        let (w, h) = (w.ceil() as u32 + 4, h.ceil() as u32 + 4);
        let pixels = p.gfx().offscreen(w, h, 1.0, |q| {
            q.text(name, q.area().inset(2.0, 0.0), TextStyle {
                color: Color::WHITE, size: 13.0, weight: 400, align: Align::Left, wrap: false,
            });
        }).unwrap_or_default();
        let mut points: Vec<_> = pixels.chunks_exact(4).enumerate().filter(|(_, c)| c[3] > 94)
            .map(|(i, _)| ((i % w as usize) as f32, (i / w as usize) as f32)).collect();
        let (mut left, mut top, mut right, mut bottom) = (w as f32, h as f32, 0.0_f32, 0.0_f32);
        for &(x, y) in &points {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
        for (x, y) in &mut points {
            *x -= left;
            *y -= top;
        }
        Self { points, columns: right - left + 1.0, rows: bottom - top + 1.0 }
    }
}

impl Titles {
    pub fn draw(&self, p: &Painter, skin: &Skin, name: &str, a: Rect, size: f32) {
        let color = skin.window.text;
        if skin.dotted_title {
            let family = p.text_family();
            let mut cache = self.0.borrow_mut();
            let dots = cache.entry((family, name.into())).or_insert_with(|| DotTitle::sample(p, name));
            if let Some(pitch) = dot_pitch(a, size, dots.columns, dots.rows, p.scale) {
                let radius = pitch * 0.38;
                let y = a.cy() - (dots.rows - 1.0) * pitch * 0.5 + if size > 11.0 { 2.0 } else { 0.0 };
                let (x, y) = p.snap_pixel_center(a.x + radius, y);
                let points = dots.points.iter().map(|&(col, row)| (x + col * pitch, y + row * pitch));
                p.circles(points, radius, color);
                return;
            }
        }
        let weight = skin.title_weight;
        let available = if skin.dotted_title { a.w } else { skin.heading_width(a) };
        let mut size = size;
        if available < a.w || skin.dotted_title {
            // A smaller size can select a different optical font face.
            for _ in 0..2 {
                let width = p.measure(name, size, weight);
                if width <= available { break; }
                size *= (available - 1.0).max(1.0) / width;
            }
        }
        halo_text(p, name, a, TextStyle { size, weight, align: Align::Left, color, wrap: false }, skin.header_halo());
    }
}

fn dot_pitch(a: Rect, size: f32, columns: f32, rows: f32, scale: f32) -> Option<f32> {
    if rows <= 0.0 || columns <= 0.0 { return None; }
    let ideal = (2.55 * (size / 26.0) * scale).round();
    let height = if size > 11.0 { a.h - 2.0 } else { a.h };
    // Reserve room for ascenders and descenders even when this title does not
    // contain them. The bitmap's tight bounds only matter if it still won't fit.
    let nominal_rows = if size > 11.0 { 14.0_f32 } else { rows };
    let limit = ((a.w / columns).min(height / nominal_rows.max(rows)) * scale).floor();
    let pixels = ideal.min(limit);
    // At small scales the miniature can show single-pixel dots.
    (pixels >= if size <= 11.0 { 1.0 } else { 2.0 }).then_some(pixels / scale)
}

impl Skin {
    fn heading_width(&self, a: Rect) -> f32 {
        if matches!(self.backdrop, BackdropKind::SkyScene | BackdropKind::SeaScene) {
            (a.w - 150.0).max(a.w * 0.6)
        } else { a.w }
    }

    pub fn subtitle(&self, p: &Painter, name: &str, a: Rect) {
        let w = self.heading_width(a);
        let size = if w < a.w { 13.0 * (w / p.measure(name, 13.0, 400).max(1.0)).min(1.0) } else { 13.0 };
        halo_text(p, name, a, TextStyle { size, weight: 400, align: Align::Left, color: self.window.dim, wrap: false }, self.header_halo());
    }
}

pub fn of(
    kind: SettingsSkin,
    dark: bool,
    accent: Color,
    _wall: [Color; 2],
    tint: f32,
    translucent: bool,
    round: f32,
    shadow: bool,
) -> Skin {
    match kind {
        SettingsSkin::Frosted => frosted(kind, dark, accent, tint, translucent, round, shadow),
        _ => {
            let mut s = frosted(kind, dark, accent, tint, translucent, round, shadow);
            s.themed();
            s
        }
    }
}

/// Composite straight-alpha `fg` over opaque `bg`.
#[cfg_attr(not(test), allow(dead_code))]
pub fn over(fg: Color, bg: Color) -> Color {
    bg.mix(fg, fg.a).alpha(1.0)
}

impl Skin {
    pub fn track_height(&self, area: Rect) -> f32 {
        if self.slider_style == SliderStyle::ThickBar {
            self.slider_track_h.min(area.h).min(area.w)
        } else {
            self.slider_track_h
        }
    }

    pub fn track_radius(&self, area: Rect) -> f32 {
        self.cap(if self.slider_style == SliderStyle::ThickBar { 7.0 } else { area.h * 0.5 }, area.h)
    }

    pub fn tab_base(&self, p: &Painter, area: Rect, count: usize) {
        if let TabsStyle::Chips { .. } = self.tabs_style {
            for i in 0..count {
                let chip = self.tab_shape(crate::ui::cell(area, count, i));
                p.fill(chip, self.cap(self.tab_radius, chip.h), self.tab_well);
            }
        } else {
            let r = self.cap(self.tab_well_radius.unwrap_or(self.tab_radius), area.h);
            p.fill(area, r, self.tab_well);
            if matches!(self.tabs_style, TabsStyle::Outline | TabsStyle::Underline { page: false }) {
                p.stroke(area.inset(0.5, 0.5), r, 1.0, self.line);
            }
        }
    }

    fn tab_shape(&self, area: Rect) -> Rect {
        if let TabsStyle::Chips { gap } = self.tabs_style {
            area.inset(((f32::from(gap) - 3.0) * 0.5).min(area.w * 0.25), 0.0)
        } else {
            area
        }
    }

    pub fn draw_tab_plate(&self, p: &Painter, area: Rect) {
        let area = self.tab_shape(area);
        let r = self.cap(self.tab_radius, area.h);
        if self.tab_shadow {
            crate::ui::draw_shadow(p, area, r, self.drop_shadow());
        }
        p.fill(area, r, self.tab_plate);
        if let Some(rim) = self.tab_rim {
            p.stroke(area, r, 0.7, rim);
        }
        match self.tabs_style {
            TabsStyle::Underline { page } => {
                let (w, h) = if page { (22.0_f32, 3.0) } else { (16.0_f32, 2.5) };
                let y = area.bottom() - h - if page { 2.0 } else { 1.0 };
                p.fill(rect(area.cx() - w.min(area.w) * 0.5, y, w.min(area.w), h), h * 0.5, self.tab_focus);
            }
            TabsStyle::Framed => p.stroke(area.inset(1.0, 1.0), r, 2.0, self.tab_focus),
            _ => {}
        }
    }

    pub fn draw_stuck_tabs(&self, p: &Painter, area: Rect, names: &[&str], selected: usize) {
        let mut s = self.clone();
        let pale = |c: Color| c.alpha(c.a * 0.45);
        s.tab_well = pale(s.tab_well);
        s.tab_plate = pale(s.tab_plate);
        s.tab_focus = pale(s.tab_focus);
        s.tab_shadow = false;
        s.tab_base(p, area, names.len());
        s.draw_tab_plate(p, crate::ui::cell(area, names.len(), selected));
        for (i, name) in names.iter().enumerate() {
            let a = crate::ui::cell(area, names.len(), i);
            let on = i == selected;
            p.text(name, a, TextStyle { size: 12.5, weight: if on { 600 } else { 400 }, align: Align::Center,
                wrap: false, color: pale(if on { s.tab_text } else { s.window.dim }) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_grid_snaps_and_falls_back_in_physical_pixels() {
        let pitch = |w, cols, k| dot_pitch(rect(0., 0., w, 35.), 26., cols, 11., k);
        for (scale, pixels) in [(1.0, 2.0), (1.25, 2.0), (1.5, 3.0), (2.0, 4.0)] {
            assert!((pitch(750., 115., scale).unwrap() * scale - pixels).abs() < 1e-5);
            assert_eq!(pitch(750., 115., scale), dot_pitch(rect(0., 0., 750., 35.), 26., 250., 14., scale));
        }
        assert_eq!(pitch(440., 220., 1.), Some(2.0));
        assert_eq!(pitch(330., 220., 1.), None);
        assert_eq!(pitch(330., 220., 1.5), Some(2.0 / 1.5));
    }

    #[test]
    fn round_prefers_white_on_accent_until_contrast_drops_below_three() {
        for (acc, white) in [(0x3686b2, true), (0x4d8dff, true), (0xf9d387, false)] {
            let ink = round_accent_ink(rgb(acc));
            assert_eq!(ink == Color::WHITE, white);
            assert!(ink.contrast(rgb(acc)) >= 3.0);
        }
    }

    #[test]
    fn new_palettes_keep_text_legible_and_only_round_follows_owner() {
        use SettingsSkin::*;
        for kind in [Sky, Sea, Dots, Round, Windows, Green, Console, Plain] {
            for dark in [true, false] {
                let make = |accent| of(kind, dark, accent, [Color::BLACK; 2], 0.62, true, 1.0, true);
                let s = make(rgb(0x126dde));
                let other = make(rgb(0xe74476));
                assert_eq!(s.window.accent != other.window.accent, kind == Round);
                if kind != Round { assert_eq!(s, other); }
                let bg = over(s.card_fill, s.window.solid);
                assert!(over(s.window.text, bg).contrast(bg) >= 4.5);
                assert!(over(s.window.dim, bg).contrast(bg) >= 3.0);
                if s.scene(1040., 706., 1.).is_none() {
                    let chosen = over(s.nav_plate, s.sidebar.solid);
                    assert!(s.nav_selected.contrast(chosen) >= 4.5);
                    assert!(s.section.contrast(s.window.solid) >= 3.0);
                    assert!(s.nav_ink(false).contrast(s.sidebar.solid) >= 4.5);
                }
                if s.rows != Rows::Grouped {
                    for bg in [bg, over(s.fold_fill.unwrap_or(s.card_fill), s.window.solid)] {
                        assert!(s.window.text.contrast(bg) >= 4.5);
                        assert!(s.window.dim.contrast(bg) >= 3.0);
                    }
                    assert!(s.btn_text.contrast(s.btn_fill) >= 4.5);
                    let well = if matches!(s.tabs_style, TabsStyle::Chips { .. }) { s.window.solid } else { over(s.tab_well, bg) };
                    assert!(s.tab_text.contrast(over(s.tab_plate, well)) >= 4.5);
                }
            }
        }
    }

    #[test]
    fn sample_scenery_under_cards_and_scrolling_text() -> windows::core::Result<()> {
        use windows::Win32::System::WinRT::*;
        let _queue = unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let gfx = smooth_compose::Gfx::new()?;
        gfx.offscreen(1, 1, 1.0, |p| {
            for letters in [["л", "а", "в"], ["a", "e", "o"]] {
                let [a, b, c] = letters.map(|letter| DotTitle::sample(p, letter));
                for d in [&a, &b, &c] {
                    assert!(d.columns > 2.0 && d.rows > 3.0);
                    assert!(d.points.iter().any(|&(x, _)| x == 0.0));
                }
                assert_ne!(a.points, b.points);
                assert_ne!(a.points, c.points);
                assert_ne!(b.points, c.points);
            }
        })?;
        for kind in [SettingsSkin::Sky, SettingsSkin::Sea] {
            for dark in [true, false] {
                let s = of(kind, dark, Color::WHITE, [Color::BLACK; 2], 0.62, true, 1.0, true);
                for (w, h, k) in [(1040., 706., 1.), (776., 510., 1.5)] {
                    let b = s.scene(w, h, k).unwrap().image(&gfx)?;
                    let start = crate::views::settings::inset(w, h) as usize;
                    let top = crate::views::settings::head_height(w, h) as usize + 56;
                    let sample = |x: usize, y: usize| {
                        let i = ((y as f32 * k) as usize * b.w as usize + (x as f32 * k) as usize) * 4;
                        let c = &b.bgra[i..i+4];
                        rgb(u32::from_le_bytes([c[0], c[1], c[2], 0]))
                    };
                    let check = |ink: Color, bg: Color, minimum: f32, x, y| {
                        let cr = over(ink, bg).contrast(bg);
                        assert!(cr >= minimum, "{kind:?} dark={dark} ({x},{y}) contrast {cr} over {bg:?}");
                    };
                    for y in (top..h as usize-16).step_by(4) {
                        for x in (start+34..w as usize-34).step_by(7) {
                            let bg = sample(x, y);
                            let card = over(s.card_fill, bg);
                            check(s.window.text, card, 4.5, x, y);
                            check(s.window.dim, card, 3.0, x, y);
                            let halo = over(s.body_halo().unwrap(), bg);
                            check(s.section, halo, 3.0, x, y);
                            check(s.window.dim, halo, 3.0, x, y);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn every_skin_builds_in_both_themes() {
        let wall = [rgb(0x284b7e), rgb(0x557aa6)];
        for kind in SettingsSkin::ALL {
            for dark in [true, false] {
                let s = of(kind, dark, rgb(0x0a84ff), wall, 0.62, true, 1.0, true);
                assert_eq!(s.kind, kind);
                assert_eq!(s.window.dark, dark);
                assert_eq!(s.sidebar.dark, dark);
                assert!((s.window.finish.vivid - 1.7).abs() < 0.01);
                assert!(s.window.finish.bevel.is_none());
                assert!(s.window.finish.drift.is_none());
                if kind == SettingsSkin::Frosted {
                    let other = of(kind, dark, rgb(0xcf477a), wall, 0.62, true, 1.0, true);
                    assert_ne!(s.window.accent, other.window.accent);
                }
            }
        }
    }

    #[test]
    fn frosted_legibility_meets_wcag_over_black_and_white_backdrops() {
        let wall = [rgb(0x284b7e), rgb(0x557aa6)];
        for dark in [true, false] {
            for tint in [0.62_f32, 0.30_f32] {
                let s = of(SettingsSkin::Frosted, dark, rgb(0x0a84ff), wall, tint, true, 1.0, true);
                for (name, pal) in [("window", &s.window), ("sidebar", &s.sidebar)] {
                    for (bg_name, backdrop) in [("black", Color::BLACK), ("white", Color::WHITE)] {
                        let surface = over(pal.tint.0, backdrop);
                        let title = over(pal.text, surface);
                        let dim = over(pal.dim, surface);
                        let cr_title = title.contrast(surface);
                        let cr_dim = dim.contrast(surface);
                        assert!(
                            cr_title >= 4.5,
                            "dark={dark} tint={tint} {name} over {bg_name}: title contrast {cr_title:.2} < 4.5"
                        );
                        assert!(
                            cr_dim >= 3.0,
                            "dark={dark} tint={tint} {name} over {bg_name}: dim contrast {cr_dim:.2} < 3.0"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn row_hover_radii_stay_concentric_within_cards() {
        let wall = [rgb(0x284b7e), rgb(0x557aa6)];
        for kind in SettingsSkin::ALL {
            for dark in [true, false] {
                let s = of(kind, dark, rgb(0x0a84ff), wall, 0.62, true, 1.0, true);
                assert!(s.row_hover_radius > 0.0 && s.row_hover_radius <= s.card_radius, "{kind:?}");
                if s.rows == Rows::Grouped || kind == SettingsSkin::Console {
                    assert!((s.card_radius - s.row_hover_radius - 6.0).abs() < 0.01, "{kind:?}");
                }
            }
        }
    }
}
