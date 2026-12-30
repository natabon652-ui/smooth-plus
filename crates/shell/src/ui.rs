//! The controls. A view is a function that draws itself and says what can be clicked;
//! anything that has to move is declared here and carried out by the compositor.
use crate::state::*;
use smooth_compose::{Align, Bitmap, Painter, TextStyle};
use smooth_core::color::{Color, Palette};
use smooth_core::{rect, Rect};
use std::rc::Rc;

pub mod g {
    //! Glyphs of Segoe Fluent Icons.
    pub const SETTINGS: char = '\u{E713}';
    pub const SLIDERS: char = '\u{E9E9}';
    pub const SEARCH: char = '\u{E721}';
    pub const WIFI: [char; 5] = ['\u{EB5E}', '\u{E872}', '\u{E873}', '\u{E874}', '\u{E701}'];
    pub const ETHERNET: char = '\u{E839}';
    pub const OFFLINE: char = '\u{F384}';
    pub const BLUETOOTH: char = '\u{E702}';
    pub const VOLUME: [char; 4] = ['\u{E992}', '\u{E993}', '\u{E994}', '\u{E995}'];
    pub const MUTE: char = '\u{E74F}';
    pub const POWER: char = '\u{E7E8}';
    pub const LOCK: char = '\u{E72E}';
    pub const MOON: char = '\u{E708}';
    pub const RESTART: char = '\u{E777}';
    pub const SIGN_OUT: char = '\u{F3B1}';
    pub const MUSIC: char = '\u{EC4F}';
    pub const PLAY: char = '\u{F5B0}';
    pub const PAUSE: char = '\u{F8AE}';
    pub const NEXT: char = '\u{F8AD}';
    pub const PREV: char = '\u{F8AC}';
    pub const SHUFFLE: char = '\u{E8B1}';
    pub const REPEAT: char = '\u{E8EE}';
    pub const REPEAT_ONE: char = '\u{E8ED}';
    pub const BELL: char = '\u{EA8F}';
    pub const CALENDAR: char = '\u{E787}';
    pub const ADD: char = '\u{E710}';
    pub const DOWNLOAD: char = '\u{E896}';
    pub const DELETE: char = '\u{E74D}';
    pub const PIN: char = '\u{E718}';
    pub const UNPIN: char = '\u{E77A}';
    pub const CLOSE: char = '\u{E711}';
    pub const CHECK: char = '\u{E73E}';
    pub const RIGHT: char = '\u{E76C}';
    pub const LEFT: char = '\u{E76B}';
    pub const DOWN: char = '\u{E70D}';
    pub const UP: char = '\u{E70E}';
    pub const BACK: char = '\u{E72B}';
    pub const UNDO: char = '\u{E7A7}';
    pub const REDO: char = '\u{E7A6}';
    pub const HEART: char = '\u{EB52}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const FILE: char = '\u{E8A5}';
    pub const GLOBE: char = '\u{E774}';
    pub const CALC: char = '\u{E8EF}';
    pub const COPY: char = '\u{E8C8}';
    pub const PASTE: char = '\u{E77F}';
    pub const CAMERA: char = '\u{E722}';
    pub const MIC: char = '\u{E720}';
    pub const SUN: char = '\u{E706}';
    pub const NIGHT: char = '\u{F08C}';
    pub const TIMER: char = '\u{E916}';
    pub const CLOCK: char = '\u{E823}';
    pub const CPU: char = '\u{E950}';
    pub const GPU: char = '\u{F211}';
    pub const MEMORY: char = '\u{EEA0}';
    pub const DISK: char = '\u{EDA2}';
    pub const NETWORK: char = '\u{E968}';
    pub const HEADPHONES: char = '\u{E7F6}';
    pub const GAMEPAD: char = '\u{E7FC}';
    pub const MOUSE: char = '\u{E962}';
    pub const DEVICE: char = '\u{E772}';
    pub const SPEAKER: char = '\u{E7F5}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const PERSON: char = '\u{E77B}';
    pub const BRUSH: char = '\u{E771}';
    pub const APPS: char = '\u{E71D}';
    pub const INFO: char = '\u{E946}';
    pub const LINK: char = '\u{E71B}';
    pub const QR: char = '\u{ED14}';
    pub const SHIELD: char = '\u{EA18}';
    pub const PICTURE: char = '\u{E8B9}';
    pub const TEXT: char = '\u{E8D2}';
    pub const MORE: char = '\u{E712}';
    pub const LEAF: char = '\u{EC0A}';
    pub const SPEED: char = '\u{EC4A}';
    pub const CODE: char = '\u{E943}';
    pub const HOME: char = '\u{E80F}';
    pub const HIDE: char = '\u{ED1A}';
    pub const WINDOW: char = '\u{E8A7}';
    pub const FOCUS: char = '\u{F272}';
    pub const TODO: char = '\u{E9D5}';
    pub const STASH: char = '\u{F0E3}';
    pub const BOLT: char = '\u{E945}';
    pub const SCREEN: char = '\u{E7F4}';
    pub const PLACE: char = '\u{E707}';
    pub const CAST: char = '\u{EC15}';
    pub const PICKER: char = '\u{EF3C}';
    pub const ACCESS: char = '\u{E776}';
    pub const NOTE: char = '\u{E70B}';
    pub const EDIT: char = '\u{E70F}';
    pub const KEY: char = '\u{E8D7}';
    pub const SEND: char = '\u{E724}';
    pub const STOP: char = '\u{E71A}';
    pub const BATTERY: [char; 11] = ['\u{E850}', '\u{E851}', '\u{E852}', '\u{E853}', '\u{E854}', '\u{E855}', '\u{E856}', '\u{E857}', '\u{E858}', '\u{E859}', '\u{E83F}'];
    pub const CHARGING: [char; 11] = ['\u{E85A}', '\u{E85B}', '\u{E85C}', '\u{E85D}', '\u{E85E}', '\u{E85F}', '\u{E860}', '\u{E861}', '\u{E862}', '\u{E83E}', '\u{EA93}'];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    Toggle(bool),
    Radio(bool),
    Slider,
    Field,
}

#[derive(Clone)]
pub struct Spot {
    pub r: Rect,
    pub act: Act,
    /// Right click.
    pub alt: Act,
    /// For screen readers.
    pub label: String,
    /// What it shows at the moment, also for them; may change while the button is held.
    pub detail: String,
    pub role: Role,
    /// Corner radius of the hover highlight; `None`: no highlight.
    pub glow: Option<f32>,
    /// A slider's value.
    pub value: f32,
    /// Shown in a bubble while hovering.
    pub tip: Option<String>,
    /// Can be dragged along the bar.
    pub drag: Option<String>,
    /// Something of the stash that can be dragged into other programs.
    pub take: Option<u64>,
    /// The sprite that gives way when this is pressed.
    pub pic: Option<String>,
}

/// A picture that keeps its identity between redraws, so it can glide to its new place.
#[derive(Clone)]
pub struct Sprite {
    pub key: String,
    pub r: Rect,
    pub draw: Drawn,
    /// Grows when the pointer comes near.
    pub magnify: bool,
}
/// The part of a control that moves when it changes. What it lies on is painted, and stays.
#[derive(Clone, PartialEq)]
pub struct Part {
    pub sculpted: bool,
    pub key: String,
    pub r: Rect,
    pub is: Is,
}
#[derive(Clone, PartialEq)]
pub enum Is {
    /// How full a thick slider is, and what it says.
    Level { value: f32, glyph: char, says: String, mark: Option<f32> },
    /// The same for a thin one, which may have a knob.
    Line { value: f32, knob: bool },
    Switch(bool),
    /// Which of these is chosen.
    Choice(Option<usize>, Vec<String>),
}
#[derive(Clone)]
pub enum Drawn {
    Icon(Rc<Bitmap>, f32),
    /// Name to take a letter from while there is no icon.
    Letter(String),
    Dot(Color),
    /// A dot on a picture, with a line of the second colour around it that keeps them apart.
    Sign(Color, Color),
    /// The mark of Start.
    Mark,
    /// An island in the settings: its sign, its name, and whether it is being held.
    Chip(char, String, bool),
    /// A pinned app tile in Start: rendered as a sprite so neighbours glide on springs while reordering.
    PinTile { icon: Option<Rc<Bitmap>>, name: String, lifted: bool, preview_folder: bool },
    /// A pinned folder tile in Start: up to four mini-icons and its label.
    FolderTile { name: String, icons: Vec<(Option<Rc<Bitmap>>, String)>, lifted: bool, editing: bool },
}
fn same_opt_bmp(a: &Option<Rc<Bitmap>>, b: &Option<Rc<Bitmap>>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => Rc::ptr_eq(x, y),
        (None, None) => true,
        _ => false,
    }
}
impl PartialEq for Drawn {
    fn eq(&self, o: &Self) -> bool {
        match (self, o) {
            (Drawn::Icon(a, x), Drawn::Icon(b, y)) => Rc::ptr_eq(a, b) && x == y,
            (Drawn::Letter(a), Drawn::Letter(b)) => a == b,
            (Drawn::Dot(a), Drawn::Dot(b)) => a == b,
            (Drawn::Sign(a, x), Drawn::Sign(b, y)) => a == b && x == y,
            (Drawn::Mark, Drawn::Mark) => true,
            (Drawn::Chip(a, b, x), Drawn::Chip(c, d, y)) => a == c && b == d && x == y,
            (
                Drawn::PinTile { icon: a, name: na, lifted: la, preview_folder: pa },
                Drawn::PinTile { icon: b, name: nb, lifted: lb, preview_folder: pb },
            ) => same_opt_bmp(a, b) && na == nb && la == lb && pa == pb,
            (
                Drawn::FolderTile { name: na, icons: ia, lifted: la, editing: ea },
                Drawn::FolderTile { name: nb, icons: ib, lifted: lb, editing: eb },
            ) => {
                na == nb
                    && la == lb
                    && ea == eb
                    && ia.len() == ib.len()
                    && ia.iter().zip(ib).all(|((ba, s1), (bb, s2))| same_opt_bmp(ba, bb) && s1 == s2)
            }
            _ => false,
        }
    }
}

/// Taskbar badge and progress bar attached to an app icon sprite.
#[derive(Clone)]
pub struct IconMark {
    pub progress: Option<smooth_platform::tray::Progress>,
    pub badge: Option<Rc<Bitmap>>,
}
impl PartialEq for IconMark {
    fn eq(&self, o: &Self) -> bool {
        self.progress == o.progress && same_opt_bmp(&self.badge, &o.badge)
    }
}

/// Circular countdown ring around a toast's close button, animated in the compositor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CountdownSpec {
    pub r: Rect,
    pub radius: f32,
    pub width: f32,
    pub color: Color,
    pub track: Color,
    /// Present remaining fraction (used for offscreen renders and reduced-motion display).
    pub fraction: f32,
}

/// Everything a view declares besides what it paints.
#[derive(Default, Clone)]
pub struct Out {
    pub spots: Vec<Spot>,
    /// Where the scrolled part goes and how tall it is.
    pub body: Option<(Rect, f32)>,
    pub caret: Option<Rect>,
    /// The selection frame; it glides between places.
    pub ring: Option<(Rect, f32)>,
    pub found: Option<Rect>,
    pub sprites: Vec<Sprite>,
    /// Taskbar marks (badge and progress bar) attached to sprites, keyed by `Sprite::key`.
    pub marks: std::collections::HashMap<String, IconMark>,
    pub parts: Vec<Part>,
    pub wave: Option<(Rect, Color)>,
    /// Round cover or note, rotated by the compositor when playing.
    pub record: Option<(Rect, RecordArt)>,
    /// Countdown ring around the close button of an island toast.
    pub countdown: Option<CountdownSpec>,
    pub thumbs: Vec<(isize, Rect)>,
    /// Text too long for its place: it scrolls by.
    pub marquee: Option<(Rect, String, TextStyle)>,
    /// Text fields: where the text starts, how wide it is, its size.
    pub edits: Vec<(Field, Rect, f32)>,
}

pub struct Ui<'a, 'p> {
    pub p: &'a mut Painter<'p>,
    pub st: &'a State,
    pub c: Palette,
    pub out: Out,
    pub ctx: Ctx,
    pub sculpted: bool,
}

/// What depends on the screen the view is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ctx {
    /// How many app buttons fit in the bar.
    pub apps: usize,
    pub monitor: isize,
    pub w: f32,
    pub h: f32,
    /// How large the bar is, compared with everything else.
    pub zoom: f32,
}
impl Ctx {
    /// The same screen measured in units `k` times as large.
    pub fn inside(self, k: f32) -> Ctx {
        Ctx { w: self.w / k, h: self.h / k, zoom: 1.0, ..self }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Normal,
    Quiet,
}

impl<'a, 'p> Ui<'a, 'p> {
    pub fn new(p: &'a mut Painter<'p>, st: &'a State, ctx: Ctx) -> Self {
        Self::with_pal(p, st, ctx, st.pal_on(ctx.monitor))
    }
    pub fn with_pal(p: &'a mut Painter<'p>, st: &'a State, ctx: Ctx, c: Palette) -> Self {
        Ui { p, st, c, out: Out::default(), ctx, sculpted: false }
    }
    pub fn style(size: f32, weight: u16, color: Color, align: Align) -> TextStyle {
        TextStyle { size, weight, align, color, wrap: false }
    }
    pub fn text(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.p.text(s, r, Self::style(size, weight, color, Align::Left));
    }
    pub fn center(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.p.text(s, r, Self::style(size, weight, color, Align::Center));
    }
    pub fn right(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.p.text(s, r, Self::style(size, weight, color, Align::Right));
    }
    /// Wrapped text. Returns its height.
    pub fn para(&self, s: &str, r: Rect, size: f32, color: Color) -> f32 {
        let h = self.p.shared().measure(s, size, 400, Some(r.w)).1;
        self.p.text(s, rect(r.x, r.y, r.w, h.min(r.h) + 1.0), TextStyle { size, weight: 400, align: Align::Left, color, wrap: true });
        h
    }
    pub fn card(&self, r: Rect) {
        self.p.fill(r, 16.0, self.c.card);
    }
    /// Make an area clickable.
    pub fn spot(&mut self, r: Rect, label: &str, glow: f32, act: Act) -> &mut Spot {
        self.out.spots.push(Spot {
            r,
            act,
            alt: Act::None,
            label: label.into(),
            detail: String::new(),
            role: Role::Button,
            glow: Some(glow),
            value: 0.0,
            tip: None,
            drag: None,
            take: None,
            pic: None,
        });
        self.out.spots.last_mut().unwrap()
    }
    pub fn icon_button(&mut self, r: Rect, glyph: char, label: &str, act: Act) -> &mut Spot {
        self.p.icon(glyph, r, 15.0, self.c.dim);
        self.icon_spot(r, label, r.h / 2.0, act)
    }
    pub fn icon_spot(&mut self, r: Rect, label: &str, radius: f32, act: Act) -> &mut Spot {
        let s = self.spot(r, label, radius, act);
        if !label.trim().is_empty() {
            s.tip = Some(label.into());
        }
        s
    }
    pub fn button(&mut self, r: Rect, glyph: Option<char>, label: &str, kind: Kind, act: Act) -> &mut Spot {
        let (bg, fg) = match kind {
            Kind::Primary => (self.c.accent, self.c.on_accent),
            Kind::Normal => (self.c.track, self.c.text),
            Kind::Quiet => (Color::BLACK.alpha(0.0), self.c.dim),
        };
        let q = if self.sculpted && kind != Kind::Quiet { 11.0 } else { (r.h / 2.0).min(14.0) };
        if self.sculpted && kind != Kind::Quiet {
            relief(self.p, r, q, bg, self.c.dark, false);
        } else {
            self.p.fill(r, q, bg);
        }
        match glyph {
            Some(gl) if label.is_empty() => self.p.icon(gl, r, 14.0, fg),
            Some(gl) => {
                let w = self.p.measure(label, 13.0, 600) + 22.0;
                let mut row = r.center(w.min(r.w - 12.0), r.h);
                self.p.icon(gl, row.cut_left(16.0), 14.0, fg);
                row.cut_left(6.0);
                self.text(label, row, 13.0, 600, fg);
            }
            None => self.center(label, r.inset(8.0, 0.0), 13.0, 600, fg),
        }
        self.spot(r, label, q, act)
    }
    /// The whole row is interactive. Padding positions only the switch itself.
    pub fn toggle(&mut self, r: Rect, pad: f32, radius: f32, on: bool, label: &str, act: Act) -> &mut Spot {
        let (w, h) = if self.sculpted { (60.0, 31.0) } else { (42.0, 24.0) };
        self.knob(rect(r.right() - pad - w, r.cy() - h / 2.0, w, h), on, label);
        let s = self.spot(r, label, radius, act);
        s.role = Role::Toggle(on);
        s
    }
    /// The switch itself, as large as `t`.
    pub fn knob(&mut self, t: Rect, on: bool, label: &str) {
        if self.sculpted {
            let shade = Color::BLACK.alpha(if self.c.dark { 0.23 } else { 0.14 });
            relief(self.p, t, t.h * 0.5, shade, self.c.dark, true);
        } else {
            self.p.fill(t, t.h / 2.0, self.c.track);
        }
        self.out.parts.push(Part { sculpted: self.sculpted, key: label.into(), r: t, is: Is::Switch(on) });
    }
    /// A thick slider that says how much, at its right end.
    pub fn level(&mut self, r: Rect, value: f32, off: bool, glyph: char, says: &str, label: &str, slide: Slide) {
        let value = if off { 0.0 } else { value.clamp(0.0, 1.0) };
        if self.sculpted {
            relief(self.p, r, r.h * 0.5, self.c.well, self.c.dark, true);
        } else {
            self.p.fill(r, r.h / 2.0, self.c.track);
        }
        let default = if self.sculpted { crate::views::settings::slider_default(&slide, self.st.cfg.bar.scale) } else { None };
        let mark = default.as_ref().map(|d| d.0);
        tick_mark(self.p, r, mark, self.c.text);
        // Light on the empty part. The full one has it in dark, and lies on this.
        self.right(says, says_at(r), 12.5, 600, self.c.text);
        self.out.parts.push(Part { sculpted: self.sculpted, key: label.into(), r, is: Is::Level { value, glyph, says: says.into(), mark } });
        let s = self.spot(r, label, r.h / 2.0, Act::Slide(slide));
        s.role = Role::Slider;
        s.tip = default.map(|d| d.1);
        s.glow = None;
        s.value = value;
    }
    /// How full a thin slider is.
    pub fn line(&mut self, b: Rect, value: f32, off: bool, knob: bool, key: &str) {
        self.p.fill(b, b.h / 2.0, self.c.track);
        self.out.parts.push(Part { sculpted: self.sculpted, key: key.into(), r: b, is: Is::Line { value: if off { 0.0 } else { value.clamp(0.0, 1.0) }, knob } });
    }
    /// A thick slider.
    pub fn slider(&mut self, r: Rect, value: f32, label: &str, slide: Slide) {
        self.level(r, value, false, ' ', "", label, slide);
    }
    pub fn segments(&mut self, r: Rect, items: &[(String, bool, Act)]) {
        if self.sculpted {
            relief(self.p, r, 12.0, self.c.well, self.c.dark, true);
        } else {
            self.p.fill(r, 12.0, self.c.well);
        }
        for (n, (label, on, act)) in items.iter().enumerate() {
            let s = self.spot(cell(r, items.len(), n), label, 9.5, act.clone());
            s.role = Role::Radio(*on);
            // The plate goes to what is chosen. A light under the pointer would look like a second one.
            s.glow = None;
        }
        let names: Vec<String> = items.iter().map(|i| i.0.clone()).collect();
        // A name may count something, and stays the same place when that changes.
        let key = names.join("|").replace(|c: char| c.is_ascii_digit() || c == ' ', "");
        self.out.parts.push(Part { sculpted: self.sculpted, key, r, is: Is::Choice(items.iter().position(|i| i.1), names) });
    }
    pub fn field(&mut self, r: Rect, f: Field, placeholder: &str, glyph: Option<char>, size: f32) {
        let on = self.st.field == Some(f);
        let fill = if on { self.c.raised } else { self.c.well };
        if self.sculpted {
            relief(self.p, r, 9.0, fill, self.c.dark, true);
            if on { self.p.stroke(r, 9.0, 1.5, self.c.accent); }
        } else {
            self.p.fill(r, (r.h / 2.0).min(14.0), fill);
        }
        let mut a = r.inset(14.0, 0.0);
        if let Some(gl) = glyph {
            self.p.icon(gl, a.cut_left(18.0), 15.0, self.c.dim);
            a.cut_left(8.0);
        }
        let s = self.spot(r, placeholder, 14.0, Act::Field(f));
        s.role = Role::Field;
        s.glow = None;
        self.edit(a, f, placeholder, size);
    }
    /// The text of a field, its selection and caret.
    pub fn edit(&mut self, a: Rect, f: Field, placeholder: &str, size: f32) {
        let empty = Default::default();
        let t = self.st.drafts.get(&f).unwrap_or(&empty);
        let on = self.st.field == Some(f);
        let secret = f == Field::WifiPassword;
        let mask = |s: String| if secret { "•".repeat(s.chars().count()) } else { s };
        let shown = mask(t.text.clone());
        if shown.is_empty() {
            self.text(placeholder, a, size, 400, self.c.faint);
        }
        let x = |at: usize| self.p.measure(&mask(t.before(at)), size, 400);
        let caret = x(t.caret);
        let marked = t.selection();
        let marked = (marked.0 != marked.1).then(|| (x(marked.0), x(marked.1)));
        // Keep the caret in view.
        let folder = f == Field::FolderName;
        let shift = (caret - a.w + if folder { 0.0 } else { 4.0 }).max(0.0);
        self.out.edits.push((f, rect(a.x - shift, a.y, a.w + shift, a.h), size));
        self.p.clip(a.inset(-1.0, 0.0));
        if let Some((l, r)) = marked.filter(|_| on) {
            let (left, right, h) = if folder {
                ((l - shift).max(0.0), (r - shift).min(a.w), (size * 1.5).min(a.h - 4.0))
            } else {
                (l - shift, r - shift, size * 1.5)
            };
            if right > left {
                self.p.fill(rect(a.x + left, a.cy() - h / 2.0, right - left, h), 4.0, self.c.accent.alpha(0.35));
            }
        }
        if !shown.is_empty() {
            self.text(&shown, rect(a.x - shift, a.y, a.w + shift + 1000.0, a.h), size, 400, self.c.text);
        }
        self.p.unclip();
        if on {
            self.out.caret = Some(rect(a.x + caret - shift, a.cy() - size * 0.7, 1.6, size * 1.4));
        }
    }
    /// Draw an app or file picture, or its first letter until it arrives.
    pub fn picture(&self, i: &IconRef, r: Rect) {
        // Out of sight there is no need to load anything either.
        if !self.p.sees(r) {
            return;
        }
        match i {
            IconRef::Glyph(gl) => self.p.icon(*gl, r, r.h * 0.56, self.c.text),
            IconRef::App(k) | IconRef::File(k) => match self.st.icon(k) {
                Some(b) => self.p.image_fit(&b, r, 1.0),
                None => letter(self.p, &self.c, &self.st.app_name(k), r),
            },
        }
    }
    /// An app in the list of an island: all of them in one shape, if wanted.
    pub fn listed(&self, id: &str, r: Rect) {
        if !self.p.sees(r) {
            return;
        }
        match self.st.shaped(id, self.st.cfg.bar.one_shape_lists) {
            Some(b) => self.p.image_fit(&b, r, 1.0),
            None => letter(self.p, &self.c, &self.st.app_name(id), r),
        }
    }
    /// An app in Start: all of them in one rounded shape, if wanted.
    pub fn start_app(&self, id: &str, r: Rect) {
        if !self.p.sees(r) {
            return;
        }
        match self.st.start_icon(id) {
            Some(b) => self.p.image_fit(&b, r, 1.0),
            None => letter(self.p, &self.c, &self.st.app_name(id), r),
        }
    }
    /// An app that makes sound. Of one that has been silenced the picture only shows through behind the crossed out
    /// speaker. Without a name it is Windows itself.
    pub fn speaker(&self, id: &str, muted: bool, r: Rect) {
        if !self.p.sees(r) {
            return;
        }
        let one = self.st.cfg.bar.one_shape_lists;
        if id.is_empty() {
            if one {
                self.p.exactly(|p| p.fill(r, r.h * crate::tile::ROUND, if muted { self.c.well } else { self.c.track }));
            }
            if !muted {
                self.p.icon(g::SPEAKER, r, r.h * if one { 0.56 } else { 0.6 }, if one { self.c.text } else { self.c.dim });
            }
        } else if !muted {
            self.listed(id, r);
        } else if let Some(b) = self.st.shaped(id, one) {
            self.p.image_fit(&b, r, 0.22);
        }
        if muted {
            self.p.icon(g::MUTE, r, r.h * 0.68, self.c.text);
        }
    }
    /// An app in the shape that all icons on the bar have.
    pub fn tile(&self, id: &str, r: Rect) {
        match self.st.bar_icon(id) {
            Some(b) => self.p.image_fit(&b, r, 1.0),
            None => letter(self.p, &self.c, &self.st.app_name(id), r),
        }
    }
    /// Who a notification is from: their picture with the app in the corner, or just the app.
    pub fn sender(&self, n: &smooth_platform::notify::Note, r: Rect) {
        let app = if n.aumid.is_empty() { IconRef::Glyph(g::BELL) } else { IconRef::App(self.st.sender(n)) };
        match n.face.as_ref().filter(|_| self.p.sees(r)).and_then(|f| Some((self.st.icon(&format!("{}{}", crate::icons::FACE, f.path))?, f.round))) {
            Some((b, round)) => {
                self.p.image(&b, r, if round { r.h / 2.0 } else { r.h * 0.26 }, 1.0);
                if !n.aumid.is_empty() {
                    let s = (r.h * 0.5).round();
                    self.picture(&app, rect(r.right() - s + 3.0, r.bottom() - s + 3.0, s, s));
                }
            }
            None => self.picture(&app, r),
        }
    }
    pub fn empty(&self, r: Rect, glyph: char, title: &str, sub: &str) {
        let a = r.center(r.w - 40.0, 78.0);
        self.p.icon(glyph, rect(a.x, a.y, a.w, 26.0), 22.0, self.c.faint);
        self.center(title, rect(a.x, a.y + 32.0, a.w, 20.0), 13.0, 600, self.c.dim);
        self.center(sub, rect(a.x, a.y + 52.0, a.w, 18.0), 12.0, 400, self.c.faint);
    }
}

pub fn letter(p: &Painter, c: &Palette, name: &str, r: Rect) {
    // All icons have this shape, however round the rest is.
    p.exactly(|p| p.fill(r, r.h * crate::tile::ROUND, c.track));
    let l: String = name.chars().next().unwrap_or('?').to_uppercase().collect();
    p.text(&l, r, Ui::style(r.h * 0.5, 600, c.dim, Align::Center));
}

/// One of `n` places side by side in `r`.
pub fn cell(r: Rect, n: usize, i: usize) -> Rect {
    r.inset(3.0, 3.0).columns(n.max(1), 3.0)[i.min(n.max(1) - 1)]
}
/// Where a thick slider says how much.
fn says_at(r: Rect) -> Rect {
    rect(r.x + r.h, r.y, r.w - r.h - 14.0, r.h)
}
/// The same surface treatment for stationary controls and animated pieces.
pub fn relief(p: &Painter, a: Rect, q: f32, base: Color, dark: bool, inset: bool) {
    let light = Color::WHITE;
    let ink = Color::BLACK;
    let rim = if dark { light.alpha(0.23) } else { ink.alpha(0.19) };
    let (top, bottom) = if inset {
        (ink.alpha(if dark { 0.14 } else { 0.08 }), light.alpha(if dark { 0.065 } else { 0.22 }))
    } else {
        (light.alpha(if dark { 0.13 } else { 0.35 }), ink.alpha(0.065))
    };
    p.fill(a, q, base);
    p.fill_gradient(a, q, &[(0.0, top), (0.46, top.alpha(0.0)), (1.0, bottom)], false);
    p.stroke(a, q, 1.0, rim);
}

fn pearl(p: &Painter, a: Rect, on: bool, c: &Palette) {
    let r = a.h * 0.385;
    let ball = a.center(2.0 * r, 2.0 * r);
    let light = Color::WHITE;
    let base = if on { light.mix(c.accent, 0.12) } else { light.mix(c.solid, if c.dark { 0.29 } else { 0.07 }) };
    p.exactly(|p| {
        p.circle(a.cx(), a.cy() + 1.4, r + 1.4, Color::BLACK.alpha(0.16));
        p.circle(a.cx(), a.cy() + 1.0, r + 0.6, Color::BLACK.alpha(0.21));
        p.fill_light(ball, r, ball.offset(-0.26 * r, -0.38 * r).inset(-r * 0.57, -r * 0.57),
            &[(0.0, light), (0.5, base), (1.0, base.mix(Color::BLACK, if on { 0.09 } else { 0.22 }))]);
        p.stroke(ball, r, 1.0, light.alpha(0.53));
    });
}
/// The centre of the round end is also the position used by pointer input.
/// Paint the same tick on both sides of the animated clip.
fn tick_mark(p: &Painter, r: Rect, at: Option<f32>, color: Color) {
    if let Some(at) = at {
        let x = r.x + r.h * 0.5 + (r.w - r.h) * at;
        p.circle(x, r.cy(), (r.h * 0.11).min(3.0), color.alpha(0.82));
    }
}

/// Piece `n` of what moves in a control, filling `a`.
pub fn draw_piece(p: &Painter, c: &Palette, part: &Part, n: usize, a: Rect) {
    if part.sculpted {
        match (&part.is, n) {
            (Is::Switch(_), 0) => return relief(p, a, a.h * 0.5, c.accent.mix(Color::BLACK, 0.12), c.dark, false),
            (Is::Switch(_), _) => return pearl(p, a, n == 2, c),
            (Is::Choice(..), 0) => return relief(p, a, 9.5, c.raised, c.dark, false),
            (Is::Level { glyph: ' ', says, .. }, 0) if says.is_empty() => return relief(p, a, a.h * 0.5, c.accent, c.dark, false),
            (Is::Level { glyph: ' ', says, mark, .. }, _) if says.is_empty() => return tick_mark(p, a, *mark, c.on_accent),
            _ => {}
        }
    }
    match (&part.is, n) {
        (Is::Level { .. }, 0) => p.fill(a, a.h / 2.0, c.accent),
        // It lies on the full part, and is seen as far as that goes.
        (Is::Level { glyph, says, .. }, _) => {
            p.icon(*glyph, rect(a.x, a.y, a.h, a.h), (a.h * 0.44).min(17.0), c.on_accent);
            p.text(says, says_at(a), Ui::style(12.5, 600, c.on_accent, Align::Right));
        }
        (Is::Line { .. } | Is::Switch(_), 0) => p.fill(a, a.h / 2.0, c.accent),
        (Is::Line { knob, .. }, _) => {
            if *knob {
                p.circle(a.cx(), a.cy(), 7.0, c.accent.mix(c.text, 0.35));
            }
        }
        (Is::Switch(_), n) => p.circle(a.cx(), a.cy(), a.h / 2.0 * 0.71, if n == 2 { c.on_accent } else { c.dim }),
        (Is::Choice(..), 0) => p.fill(a, 9.5, c.raised),
        (Is::Choice(on, names), _) => {
            for (i, name) in names.iter().enumerate() {
                let on = *on == Some(i);
                p.text(name, cell(a, names.len(), i).inset(4.0, 0.0), Ui::style(12.5, if on { 600 } else { 400 }, if on { c.text } else { c.dim }, Align::Center));
            }
        }
    }
}
/// All of it where it belongs, for pictures without the compositor.
pub fn draw_part(p: &mut Painter, c: &Palette, part: &Part) {
    use crate::moving::{end, middle};
    let r = part.r;
    match &part.is {
        Is::Level { glyph, says, mark, .. } => {
            let full = end(part);
            if part.sculpted {
                relief(p, full, r.h * 0.5, c.accent, c.dark, false);
            } else {
                p.fill(full, r.h / 2.0, c.accent);
            }
            p.icon(*glyph, rect(r.x, r.y, r.h, r.h), (r.h * 0.44).min(17.0), c.on_accent);
            p.clip(full);
            tick_mark(p, r, *mark, c.on_accent);
            p.text(says, says_at(r), Ui::style(12.5, 600, c.on_accent, Align::Right));
            p.unclip();
        }
        Is::Line { .. } => {
            if end(part).w > 0.0 {
                p.fill(end(part), r.h / 2.0, c.accent);
            }
            draw_piece(p, c, part, 1, rect(middle(part) - 8.0, r.cy() - 8.0, 16.0, 16.0));
        }
        Is::Switch(on) => {
            if *on {
                draw_piece(p, c, part, 0, r);
            }
            draw_piece(p, c, part, 1 + *on as usize, rect(middle(part) - r.h / 2.0, r.y, r.h, r.h));
        }
        Is::Choice(on, names) => {
            if let Some(i) = on {
                draw_piece(p, c, part, 0, cell(r, names.len(), *i));
            }
            draw_piece(p, c, part, 1, r);
        }
    }
}

/// What stays behind for a moment when the icons leave a folder.
pub fn folder_plate(p: &Painter, c: &Palette, r: Rect, label: Option<&str>) -> Rect {
    let back = crate::views::start::folder_back(r);
    p.fill(back, 12.0, c.track);
    if let Some(name) = label {
        p.text(name, rect(r.x + 9.0, r.bottom() - 31.0, r.w - 18.0, 20.0), Ui::style(12.0, 400, c.text, Align::Center));
    }
    back
}

/// How wide the line around a dot on a picture is.
pub const SIGN_LINE: f32 = 1.5;

pub fn draw_sprite(p: &Painter, c: &Palette, d: &Drawn, r: Rect) {
    match d {
        Drawn::Icon(b, o) => p.image_fit(b, r, *o),
        Drawn::Letter(n) => letter(p, c, n, r),
        Drawn::Dot(col) => p.fill(r, r.h / 2.0, *col),
        Drawn::Sign(col, line) => p.exactly(|p| {
            p.circle(r.cx(), r.cy(), r.h / 2.0, *line);
            p.circle(r.cx(), r.cy(), r.h / 2.0 - SIGN_LINE, *col);
        }),
        Drawn::Chip(glyph, name, held) => {
            let (back, icon, text) = if *held { (c.accent, c.on_accent, c.on_accent) } else { (c.raised, c.dim, c.text) };
            relief(p, r, 12.0, if *held { back } else { c.track }, c.dark, false);
            let area = if name.is_empty() { r } else { rect(r.x, r.y + 10.0, r.w, 20.0) };
            p.icon(*glyph, area, 16.0, icon);
            let at = rect(r.x + 2.0, r.bottom() - 26.0, r.w - 4.0, 18.0);
            p.text(name, at, Ui::style(fitting(p, name, 11.0, 600, at.w), 600, text, Align::Center));
        }
        Drawn::Mark => {
            let s = r.h * 0.285;
            logo(p, c, r.center(s * 2.0 + 2.0, s * 2.0 + 2.0), s);
        }
        Drawn::PinTile { icon, name, lifted, preview_folder } => {
            let q = r.inset(4.0, 3.0);
            let pic = rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0);
            if *lifted {
                p.fill(pic, 11.0, c.track);
            } else {
                if *preview_folder {
                    let back = crate::views::start::folder_back(r);
                    p.fill(back, 12.0, c.track);
                    let mr = crate::views::start::folder_slot(back, 0);
                    match icon {
                        Some(b) => p.image_fit(b, mr, 1.0),
                        None => letter(p, c, name, mr),
                    }
                } else {
                    match icon {
                        Some(b) => p.image_fit(b, pic, 1.0),
                        None => letter(p, c, name, pic),
                    }
                }
                p.text(name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), Ui::style(12.0, 400, c.text, Align::Center));
            }
        }
        Drawn::FolderTile { name, icons, lifted, editing } => {
            let back = folder_plate(p, c, r, (!*lifted && !*editing).then_some(name));
            if !*lifted {
                if icons.is_empty() {
                    p.icon(g::FOLDER, back, 24.0, c.dim);
                }
                for (n, (ico, app_name)) in icons.iter().take(4).enumerate() {
                    let mr = crate::views::start::folder_slot(back, n);
                    match ico {
                        Some(b) => p.image_fit(b, mr, 1.0),
                        None => letter(p, c, app_name, mr),
                    }
                }
            }
        }
    }
}
/// The size at which a short name still fits, but never too small to read.
pub fn fitting(p: &Painter, s: &str, size: f32, weight: u16, w: f32) -> f32 {
    (size * (w - 1.0) / p.measure(s, size, weight).max(1.0)).clamp(size - 1.5, size)
}
/// Three drops around a point and a plus, each `s` wide, in the corners of `r`.
pub fn logo(p: &Painter, c: &Palette, r: Rect, s: f32) {
    let light = c.accent.mix(c.text, 0.55);
    let (right, low) = (r.right() - s, r.bottom() - s);
    for (x, y, col) in [(r.x, r.y, c.accent), (right, r.y, light), (r.x, low, light)] {
        p.exactly(|p| p.fill(rect(x, y, s, s), s * 0.38, col));
    }
    let t = s * 0.37;
    let plus = smooth_core::color::rgb(0xffb86b);
    p.fill(rect(right, low + (s - t) / 2.0, s, t), t / 2.0, plus);
    p.fill(rect(right + (s - t) / 2.0, low, t, s), t / 2.0, plus);
}

#[derive(Clone)]
pub enum RecordArt {
    Cover(Rc<Bitmap>),
    Note,
}

impl RecordArt {
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Cover(a), Self::Cover(b)) => Rc::ptr_eq(a, b),
            (Self::Note, Self::Note) => true,
            _ => false,
        }
    }
}

pub fn music_icon(p: &Painter, r: Rect, radius: f32) {
    use smooth_core::color::rgb;
    let hues = [(0.0, rgb(0xff7a9c)), (1.0, rgb(0x8a5cf6))];
    p.exactly(|p| p.fill_gradient(r, radius, &hues, false));
    p.icon(g::MUSIC, r, r.w * 0.62, rgb(0xffffff));
}

pub fn draw_record(p: &Painter, c: &Palette, art: &RecordArt, r: Rect) {
    let d = r.w.min(r.h);
    if d <= 2.0 {
        return;
    }
    let disc = r.center(d, d).inset(0.35, 0.35);
    let rad = disc.w / 2.0;
    p.exactly(|p| {
        match art {
            RecordArt::Cover(bmp) => p.image(bmp, disc, rad, 1.0),
            RecordArt::Note => music_icon(p, disc, rad),
        }
        // Very faint concentric groove rings and angled groove glint.
        p.arc(disc.cx(), disc.cy(), rad * 0.82, 0.55, 0.0, 1.0, Color::WHITE.alpha(0.09));
        p.arc(disc.cx(), disc.cy(), rad * 0.64, 0.55, 0.0, 1.0, Color::BLACK.alpha(0.11));
        p.arc(disc.cx(), disc.cy(), rad * 0.46, 0.50, 0.0, 1.0, Color::WHITE.alpha(0.07));
        let sheen = smooth_core::design::Slope {
            stops: [
                (0.0, Color::WHITE.alpha(0.0)),
                (0.28, Color::WHITE.alpha(0.0)),
                (0.45, Color::WHITE.alpha(0.16)),
                (0.50, Color::WHITE.alpha(0.04)),
                (0.55, Color::WHITE.alpha(0.12)),
                (0.72, Color::WHITE.alpha(0.0)),
            ],
            from: (0.0, 0.0),
            to: (1.0, 1.0),
        };
        p.fill_slope(disc, rad, &sheen);
        p.stroke(disc, rad, 0.75, Color::BLACK.alpha(0.24));
        // Small spindle hole in the centre with a subtle recessed rim.
        let hole = match art {
            RecordArt::Cover(_) => (rad * 0.21).clamp(2.2, 3.6),
            RecordArt::Note => (rad * 0.10).clamp(1.0, 1.6),
        };
        p.circle(disc.cx(), disc.cy(), hole + 0.9, Color::BLACK.alpha(0.36));
        p.circle(disc.cx(), disc.cy(), hole + 0.35, Color::WHITE.alpha(0.22));
        let center = if c.dark { c.solid.mix(Color::BLACK, 0.35) } else { c.solid };
        p.circle(disc.cx(), disc.cy(), hole, center);
    });
}

/// Progress bar bounds inside an app icon `r` (in DIPs), sitting cleanly inside the icon's bottom shape.
pub fn mark_bar_rect(r: Rect) -> Rect {
    let s = r.w.min(r.h);
    let h = (s * 0.115).clamp(2.5, 4.0);
    let inset_x = (s * 0.12).max(2.0);
    let inset_b = (s * 0.06).max(1.2);
    let w = (r.w - inset_x * 2.0).max(h);
    rect(r.x + (r.w - w) / 2.0, r.bottom() - inset_b - h, w, h)
}

const RIM: f32 = 0.6;
pub const BADGE_END: f32 = 17.0;

/// Outer bounds including the rim. Keep the visible picture at least 14 physical pixels.
pub fn mark_badge_rect(r: Rect, k: f32, zoom: f32, bar: Option<(smooth_core::config::Edge, f32)>) -> Rect {
    use crate::views::bar::{H, SLOT};
    use smooth_core::config::Edge;
    let icon = r.w.min(r.h);
    let diameter = ((12.0 + icon * 0.15).max(14.0 / k) * zoom).min(26.0);
    let q = diameter * 0.5 + RIM;
    let corner = icon * zoom * 0.5 - diameter * 0.1;
    let (x, y) = if let Some((edge, length)) = bar {
        // Leave space for a fully magnified neighbour and the rounded ends of the glass.
        let reach = corner.min(SLOT - icon * crate::surface::GROWTH * 0.5 - q - 1.0);
        let along = edge.along(r.cx(), r.cy()) + if edge.vertical() { -reach } else { reach };
        // The left bar has its running indicator on the right, so mirror the badge.
        let near = (H * 0.5 - 1.0 - corner).max(q + 2.0);
        let across = if edge == Edge::Right { H - near } else { near };
        edge.xy(along.clamp(BADGE_END, (length - BADGE_END).max(BADGE_END)), across)
    } else {
        (r.cx() + corner, r.cy() - corner)
    };
    rect(x - q, y - q, q * 2.0, q * 2.0)
}

#[test]
fn badge_fits_glass_and_layer_at_both_ends() {
    use crate::views::bar::{H, SLOT};
    use smooth_core::config::Edge;
    let length = 5.0 * SLOT + 10.0;
    for &edge in Edge::ALL {
        let (w, h) = edge.xy(length, H);
        for k in [0.6, 1.0, 1.5].into_iter().flat_map(|scale| [1.0, 1.25, 1.5].map(|dpi| scale * dpi)) {
            for size in [16.0, 26.0, 32.0] {
                for center in [5.0 + SLOT * 1.5, length - 5.0 - SLOT * 0.5] {
                    let (x, y) = edge.xy(center, if edge == Edge::Right { 21.0 } else { 19.0 });
                    let icon = rect(x - size / 2.0, y - size / 2.0, size, size);
                    let badge = |z| mark_badge_rect(icon, k, z, Some((edge, length)));
                    let rest = badge(1.0);
                    assert!(badge(crate::surface::GROWTH).w > rest.w);
                    for z in [1.0, 1.2, crate::surface::GROWTH] {
                        let b = badge(z);
                        assert!(b.x >= 0.0 && b.y >= 0.0 && b.right() <= w && b.bottom() <= h);
                        let along = edge.along(b.cx(), b.cy());
                        let across = edge.along(b.cy(), b.cx());
                        let d = along - along.clamp(20.0, length - 20.0);
                        assert!(d.hypot(across - 20.0) + b.w / 2.0 <= 20.0);
                        let from_dot = if edge == Edge::Right { H - across } else { across };
                        assert!(from_dot + b.w / 2.0 < 34.0);
                        assert!((along - center).abs() + b.w / 2.0 + size * crate::surface::GROWTH / 2.0 < SLOT);
                        assert!((b.w - RIM * 2.0) * k >= 13.999);
                        // The independent badge texture is sampled at twice the resting scale.
                        let layer = (rest.w * k * 2.0).ceil();
                        assert!(b.w * k <= layer && b.h * k <= layer);
                    }
                }
            }
        }
    }
    let b = mark_badge_rect(rect(0.0, 0.0, 40.0, 40.0), 1.0, 1.0, None);
    assert_eq!(b.w - RIM * 2.0, 18.0);
}

/// A dot of one colour, with no number or sign in it.
fn plain_dot(b: &Bitmap) -> bool {
    let (cx, cy, q) = (b.w as f32 * 0.5, b.h as f32 * 0.5, b.w.min(b.h) as f32 * 0.33);
    let inside: Vec<&[u8]> = b
        .bgra
        .chunks_exact(4)
        .enumerate()
        .filter(|(i, _)| ((*i as u32 % b.w) as f32 + 0.5 - cx).hypot((*i as u32 / b.w) as f32 + 0.5 - cy) <= q)
        .map(|(_, p)| p)
        .collect();
    let n = inside.len().max(1) as i32;
    let mean = [0, 1, 2, 3].map(|c| inside.iter().map(|p| p[c] as i32).sum::<i32>() / n);
    let off = inside.iter().filter(|p| (0..4).any(|c| (p[c] as i32 - mean[c]).abs() > 36)).count();
    !inside.is_empty() && mean[3] > 200 && off * 50 <= inside.len()
}

#[test]
fn only_a_badge_without_a_number_is_a_dot() {
    let disc = |digit: bool| {
        let px = (0..32 * 32).flat_map(|i| {
            let (x, y) = (i % 32, i / 32);
            let d = (x as f32 - 15.5).hypot(y as f32 - 15.5);
            if digit && (14..18).contains(&x) && (9..23).contains(&y) { [255; 4] } else if d < 15.0 { [40, 40, 240, 255] } else { [0; 4] }
        });
        Bitmap::new(32, 32, px.collect())
    };
    assert!(plain_dot(&disc(false)));
    assert!(!plain_dot(&disc(true)));
    assert!(!plain_dot(&Bitmap::new(8, 8, vec![0; 256])));
}

pub fn draw_badge(p: &Painter, dark: bool, badge: &Bitmap, r: Rect) {
    // There is nothing to read in a dot, so it need not cover the icon.
    let r = if plain_dot(badge) { r.inset(r.w * 0.25, r.h * 0.25) } else { r };
    p.exactly(|p| {
        p.circle(r.cx(), r.cy(), r.w * 0.5, if dark { Color::BLACK } else { Color::WHITE });
        p.image_fit(badge, r.inset(RIM, RIM), 1.0);
    });
}

pub fn mark_track_color(_c: &Palette) -> Color {
    Color::BLACK.alpha(0.55)
}

pub fn mark_progress_color(c: &Palette, p: smooth_platform::tray::Progress) -> Color {
    use smooth_platform::tray::Progress::*;
    match p {
        Busy | Going(_) => c.accent,
        Paused(_) => c.warn,
        Failed(_) => c.bad,
    }
}

/// Draw a taskbar progress bar and/or badge overlay onto an app icon (static / offscreen / More apps).
pub fn draw_icon_mark(p: &Painter, c: &Palette, m: &IconMark, icon_r: Rect, badge_r: Rect) {
    if let Some(prog) = m.progress {
        let bar = mark_bar_rect(icon_r);
        let q = bar.h / 2.0;
        let track = mark_track_color(c);
        let fill = mark_progress_color(c, prog);
        p.exactly(|p| {
            p.fill(bar, q, track);
            match prog {
                smooth_platform::tray::Progress::Busy => {
                    let seg_w = (bar.w * 0.40).max(bar.h).min(bar.w);
                    let seg_x = bar.x + (bar.w - seg_w) * 0.5;
                    p.fill(rect(seg_x, bar.y, seg_w, bar.h), q, fill);
                }
                smooth_platform::tray::Progress::Going(v)
                | smooth_platform::tray::Progress::Paused(v)
                | smooth_platform::tray::Progress::Failed(v) => {
                    let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
                    if v > 0.001 {
                        let w = (bar.w * v).max(bar.h).min(bar.w);
                        p.fill(rect(bar.x, bar.y, w, bar.h), q, fill);
                    }
                }
            }
        });
    }
    if let Some(badge) = &m.badge {
        draw_badge(p, c.dark, badge, badge_r);
    }
}

/// `1,5 GB` style, short.
pub fn bytes(n: u64) -> String {
    let n = n as f64;
    let (v, u) = match n {
        n if n >= 1e12 => (n / 1099511627776.0, "TB"),
        n if n >= 1e9 => (n / 1073741824.0, "GB"),
        n if n >= 1e6 => (n / 1048576.0, "MB"),
        _ => (n / 1024.0, "KB"),
    };
    let s = if v >= 100.0 || u == "KB" { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{} {u}", if smooth_core::i18n::russian() { s.replace('.', ",") } else { s })
}
