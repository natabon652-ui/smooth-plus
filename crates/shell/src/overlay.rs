//! One screen: its two windows, the islands and whatever is open above them.
use crate::clips::Flight;
use crate::layout;
use crate::state::*;
use crate::surface::{px, Cx, Place, Surface};
use crate::ui::{Ctx, Spot};
use crate::views;
use crate::win;
use smooth_compose::parts::{Frame, Lens, RingWant, SpinWant};
use smooth_compose::play::{Away, Carrier, Held, Touch};
use smooth_compose::glass::Shade;
use smooth_compose::thumbs::Way;
use smooth_compose::{Backdrop, Bitmap, Gfx, GlassStyle, Layer, Thumbs};
use smooth_core::config::{Edge, FullscreenBar, Island};
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Spring};
use smooth_platform::taskbar::Strip;
use smooth_platform::util::Monitor;
use smooth_platform::wins::Landing;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// What it shows, where it is, and the point it grows out of, in pixels.
type Card = (What, Rect, Option<(f32, f32)>);
use windows::core::*;
use windows::Win32::Foundation::RECT;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsWindowVisible};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;

/// Something open on a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub what: What,
    pub monitor: isize,
    /// What it belongs to: an island, a button, the point of a click.
    pub from: Rect,
    /// Bounds of the panel whose passive rows share one moving hint.
    pub row_tip: Option<Rect>,
    /// The island that is or is in, and the offset from its top left corner.
    pub on: Option<(Island, f32, f32)>,
    /// The island it has grown out of. That does not change while it is open.
    pub grows: Option<Island>,
    /// The island it has opened around, which stays to be seen. Nor does that.
    pub hosts: Option<Island>,
}
impl Panel {
    pub fn new(what: What, monitor: isize, from: Rect) -> Panel {
        Panel { what, monitor, from, row_tip: None, on: None, grows: None, hosts: None }
    }
    /// Remember the island it belongs to, going by where the islands are now.
    pub fn hold(&mut self, places: impl IntoIterator<Item = (Island, Rect)>) {
        let f = self.from;
        self.on = places.into_iter().find(|(_, r)| r.contains(f.cx(), f.cy())).map(|(i, r)| (i, f.x - r.x, f.y - r.y));
    }
    /// The bar moves when an island next to it grows or shrinks. What is open goes along with its own.
    pub fn follow(&mut self, places: &[(Island, Rect)]) {
        if let Some((i, dx, dy)) = self.on {
            if let Some((_, r)) = places.iter().find(|p| p.0 == i) {
                self.from.x = r.x + dx;
                self.from.y = r.y + dy;
            }
        }
    }
}

/// A window taken from the bar by its picture, on its way to another place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cargo {
    pub win: isize,
    /// Not a window but an app from Start, the one in `State::lifted`.
    pub app: bool,
    /// The pointer, on the desktop, and where on the picture it holds it, in units of the interface.
    pub at: (i32, i32),
    pub grip: (f32, f32),
    /// The part of the desktop where letting go puts it back.
    pub home: Rect,
    /// Where it goes when it is let go now, if anywhere.
    pub to: Option<Landing>,
}

impl Cargo {
    pub fn pin(at: (i32, i32)) -> Self {
        let (w, h) = views::start::LIFTED;
        Self { win: 0, app: true, at, grip: (w / 2.0, h / 2.0), home: Rect::default(), to: None }
    }
    pub fn bounds(&self, origin: (i32, i32), scale: f32) -> Rect {
        let (x, y) = ((self.at.0 - origin.0) as f32 / scale, (self.at.1 - origin.1) as f32 / scale);
        let (w, h) = if self.app { views::start::LIFTED } else { views::widgets::PREVIEW };
        rect(x - self.grip.0, y - self.grip.1, w, h)
    }
}

/// Which island is replaced by a panel when that is opened now, if any.
pub fn grows_from(st: &State, w: &What) -> Option<Island> {
    if st.cfg.bar.floating_panels || hosted_by(st, w).is_some() {
        None
    } else {
        panel_owner(st, w)
    }
}
/// How long glass takes to be an island again, to less than a pixel.
fn back(on: Option<Spring>) -> Duration {
    on.map_or(Duration::ZERO, |s| Duration::from_secs_f32(s.settle(0.00005)))
}
/// Which island stays to be seen while its glass turns into a panel, if any: what is on it lies on the panel then, to
/// be read and clicked. All of them do: whatever opens, the row stays whole. Where it is too long for the others to make
/// room, the glass turns into both: the island, and the panel beside it.
pub fn hosted_by(st: &State, w: &What) -> Option<Island> {
    panel_owner(st, w).filter(|_| !st.cfg.bar.floating_panels)
}

/// The island that normally expands, even when the panel is set to float. If it was taken off the bar,
/// the next best that is there; the apps always are.
pub fn panel_owner(st: &State, w: &What) -> Option<Island> {
    use Island::*;
    let list = match w {
        // Where its button is.
        What::Start => [Apps, Apps, Apps],
        What::Notes => [Notes, Pill, Apps],
        What::Home | What::Clips | What::Update | What::Code | What::Shot => [Pill, Status, Apps],
        What::Quick(_) | What::Weather | What::Downloads => [Status, Pill, Apps],
        // The apps that did not fit: those that did must stay to be seen.
        What::Widget(Apps) => return None,
        What::Widget(i) => [*i, Pill, Apps],
        _ => return None,
    };
    // What the pill has come out to tell opens from there.
    let out = matches!(w, What::Home | What::Update | What::Code | What::Shot) && st.speaks();
    list.into_iter().find(|i| st.cfg.bar.shows(*i) || *i == Pill && out)
}
/// The point of `r` that is nearest to a button. What grows out of it never lies on the glass beside it: the window
/// manager shows that without its blur for a moment when something in front of it moves away.
fn within(r: Rect, x: f32, y: f32) -> (f32, f32) {
    (x.clamp(r.x, r.right().max(r.x)), y.clamp(r.y, r.bottom().max(r.y)))
}
pub fn in_the_middle(w: &What) -> bool {
    matches!(w, What::Settings(_) | What::Welcome(_) | What::Switcher)
}

/// How much of the bar a screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Here,
    /// Only the pill, because it has something to say.
    Pill,
    /// Nothing of it, but there is a panel in the middle of the screen.
    Panel,
    /// Nothing at all, and the window is gone too.
    Gone,
}

/// What decides about that.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    /// The bar is not wanted right now.
    pub away: bool,
    /// The pointer called it back.
    pub revealed: bool,
    /// Something belonging to the bar is open.
    pub used: bool,
    pub middle: bool,
    pub news: bool,
}
impl Side {
    pub fn of(s: Scene) -> Side {
        match s {
            _ if !s.away || s.revealed || s.used => Side::Here,
            _ if s.news => Side::Pill,
            _ if s.middle => Side::Panel,
            _ => Side::Gone,
        }
    }
    pub fn shows(self, i: Island) -> bool {
        match self {
            Side::Here => true,
            Side::Pill => i == Island::Pill,
            Side::Panel | Side::Gone => false,
        }
    }
}

#[derive(Default, Clone)]
pub struct Shown {
    pub panel: Option<Panel>,
    /// The settings. They stay until they are closed, whatever else opens and closes above them.
    pub desk: Option<Panel>,
    /// Something is full screen there and in use, so for now they are out of its way.
    pub desk_off: bool,
    /// Folded rail origin in virtual desktop pixels and DPI relative to the owning overlay.
    pub desk_at: Option<(i32, i32, f32)>,
    pub menu: Option<Panel>,
    pub tip: Option<Panel>,
    /// Volume of one app, beside its icon on the bar.
    pub app_volume: Option<Panel>,
    /// The colour preview outlives hover and the bar itself.
    pub picker: Option<Panel>,
    /// An island under the pointer while it is being dragged, and the pointer's place.
    pub held: Option<(Island, f32)>,
    pub cargo: Option<Cargo>,
}

/// The layers of a screen, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Menu,
    Sheet,
    Pop,
    Bar(Island),
    /// The settings lie under everything that opens.
    Desk,
}

/// Display windows covering one screen, ordered bottom to top.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum WindowLayer {
    Bar,
    Popup,
    Over,
}

const DISPLAY_LAYERS: [WindowLayer; 3] = [WindowLayer::Bar, WindowLayer::Popup, WindowLayer::Over];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SurfaceTarget {
    Desk,
    Layer(WindowLayer),
}

/// Which display window owns a floating popup or panel.
/// Move additional popups off `WindowLayer::Bar` by listing them here.
pub(crate) fn popup_layer(what: &What) -> WindowLayer {
    match what {
        What::Windows(_) => WindowLayer::Popup,
        What::Menu(_) | What::Tip(_) | What::SettingsTip(..) | What::AppVolume => WindowLayer::Over,
        _ => WindowLayer::Bar,
    }
}

fn surface_target(what: &What, hosted: bool) -> SurfaceTarget {
    if matches!(what, What::Settings(_)) {
        SurfaceTarget::Desk
    } else if hosted {
        SurfaceTarget::Layer(WindowLayer::Bar)
    } else {
        SurfaceTarget::Layer(popup_layer(what))
    }
}

fn surface_layer(s: &Surface) -> Option<WindowLayer> {
    match surface_target(&s.what, s.hosts().is_some()) {
        SurfaceTarget::Layer(layer) => Some(layer),
        SurfaceTarget::Desk => None,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct LayerState {
    active: bool,
    leaving: bool,
    thumbs: bool,
}
impl LayerState {
    fn any(self) -> bool {
        self.active || self.leaving || self.thumbs
    }
}

fn layer_window_visible(layer: WindowLayer, side: Side, hide_pending: bool, state: LayerState) -> bool {
    match layer {
        WindowLayer::Bar => side != Side::Gone || hide_pending || state.any(),
        WindowLayer::Popup | WindowLayer::Over => state.any(),
    }
}

fn tip_visible(what: &What, side: Side, desk_off: bool) -> bool {
    if what.is_settings_tip() { !desk_off } else { side != Side::Gone }
}

fn raise_layers_order(layers: &win::Layers, side: Side, kept_off: bool, visible: [bool; 3]) -> Vec<isize> {
    if side != Side::Gone {
        return vec![layers.show, layers.popup, layers.over, layers.input];
    }
    if kept_off {
        return vec![];
    }
    let mut out = Vec::with_capacity(4);
    for (on, hwnd) in visible.into_iter().zip([layers.show, layers.popup, layers.over]) {
        if on {
            out.push(hwnd);
        }
    }
    out.push(layers.input);
    out
}

struct Leaving {
    surface: Surface,
    carrier: Option<Carrier>,
    target: SurfaceTarget,
}

pub struct Overlay {
    pub m: Monitor,
    pub edge: Edge,
    pub round: f32,
    pub changing_theme: bool,
    pub scale: f32,
    pub ctx: Ctx,
    pub show: isize,
    /// Click-through layer above `show` for window previews and future popups.
    pub popup: isize,
    /// Click-through layer above `popup` (and its DWM thumbnails) for tooltips and context menus.
    pub over: isize,
    pub input: isize,
    pub drops: Rc<crate::drop::Bar>,
    pub settings_hwnd: isize,
    nav_clip: Option<(Instant, i32)>,
    desk_bounds: Option<(i32, i32, i32, i32)>,
    pub desk_map: DeskMap,
    _settings_target: DesktopWindowTarget,
    settings_region: Vec<(i32, i32, i32, i32, i32)>,
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    _popup_target: DesktopWindowTarget,
    _over_target: DesktopWindowTarget,
    /// The settings, the islands, what opens above them, isolated popups, and tooltips/menus above DWM thumbnails.
    desks: ContainerVisual,
    bars: ContainerVisual,
    panels: ContainerVisual,
    popup_panels: ContainerVisual,
    over_panels: ContainerVisual,
    touch: Touch,
    style: GlassStyle,
    wall: Option<Layer>,
    lens: Lens,
    /// Are the icons under it larger now?
    lensed: Cell<bool>,
    bar_thumbs: Thumbs,
    bar_thumbs_at: Option<Instant>,
    popup_thumbs: Thumbs,
    popup_thumbs_at: Option<Instant>,
    strip: Option<Strip>,
    // Available bounds for the row in local units, excluding neighbouring docks.
    strip_room: Option<Rect>,
    pub bar: Vec<(Island, Surface)>,
    /// What takes each of them over the edge and back.
    carriers: Vec<(Island, Carrier)>,
    pop: Option<Surface>,
    /// What an island has to reach across to a panel beside it.
    neck: Option<Rect>,
    sheet: Option<Surface>,
    desk: Option<Surface>,
    menu: Option<Surface>,
    tip: Option<Surface>,
    /// The picture under the pointer, and the outline and the shade of the place the window goes to.
    cargo: Option<Surface>,
    target: Option<[Frame; 2]>,
    leaving: Vec<Leaving>,
    /// Drag previews fading out after a drop, and when to remove them.
    fading_drags: Vec<(ContainerVisual, Instant)>,
    /// Only one screenshot can own the pill. Fading clipboard drags are independent.
    shot_flight: Option<ContainerVisual>,
    /// What is being dragged out of the stash.
    held: Option<Held>,
    region: Vec<(i32, i32, i32, i32, i32)>,
    pub side: Side,
    /// The pill is out without the others, so it takes the middle of the screen.
    alone: bool,
    /// What was out of sight goes to its new place unseen.
    unseen: bool,
    /// Something is full screen here, and the edge belongs to it.
    kept_off: bool,
    /// Takes no clicks at all, because a game is on this screen.
    vanished: bool,
    hide_at: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq)]
pub struct DeskMap {
    dx: f32,
    dy: f32,
    pub z: f32,
}
impl Default for DeskMap {
    fn default() -> Self { Self { dx: 0.0, dy: 0.0, z: 1.0 } }
}
impl DeskMap {
    pub fn x(self, x: f32) -> i32 { (self.dx + x * self.z).round() as i32 }
    pub fn y(self, y: f32) -> i32 { (self.dy + y * self.z).round() as i32 }
    pub fn local(self, x: i32, y: i32) -> (i32, i32) {
        (((x as f32 - self.dx) / self.z).round() as i32, ((y as f32 - self.dy) / self.z).round() as i32)
    }
    // Win32 regions have binary edges. Let the antialiased glass draw the
    // visible contour, including at fractional scales.
    fn clip(self, (l, t, r, b, q): (i32, i32, i32, i32, i32)) -> (i32, i32, i32, i32, i32) {
        (self.x(l as f32) - 2, self.y(t as f32) - 2, self.x(r as f32) + 2, self.y(b as f32) + 2, (q as f32 * self.z).round() as i32 + 2)
    }
}

// Explorer can keep a full taskbar reservation after its window is hidden.
// Only reclaim the visual gap if that exact strip belongs to hidden Explorer.
// A second dock on the same edge makes the gap larger and must stay clear.
fn hidden_taskbar(gap: RECT) -> bool {
    smooth_platform::taskbar::explorer_bars().into_iter().any(|h| unsafe {
        let mut r = RECT::default();
        !IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() && r == gap
    })
}

fn row_bounds(edge: Edge, screen: RECT, strip: RECT, hidden: impl FnOnce(RECT) -> bool) -> RECT {
    let gap = match edge {
        Edge::Top => RECT { bottom: strip.top, ..screen },
        Edge::Bottom => RECT { top: strip.bottom, ..screen },
        Edge::Left => RECT { right: strip.left, ..screen },
        Edge::Right => RECT { left: strip.right, ..screen },
    };
    let reclaim = gap.top < gap.bottom && gap.left < gap.right && hidden(gap);
    // Keep perpendicular reservations and never move the actual AppBar.
    match edge {
        Edge::Top => RECT { top: if reclaim { screen.top } else { strip.top }, bottom: screen.bottom, ..strip },
        Edge::Bottom => RECT { top: screen.top, bottom: if reclaim { screen.bottom } else { strip.bottom }, ..strip },
        Edge::Left => RECT { left: if reclaim { screen.left } else { strip.left }, right: screen.right, ..strip },
        Edge::Right => RECT { left: screen.left, right: if reclaim { screen.right } else { strip.right }, ..strip },
    }
}

impl Overlay {
    pub fn new(gfx: &Rc<Gfx>, st: &State, m: &Monitor) -> Result<Overlay> {
        let layers = win::pair(m.x, m.y, m.w, m.h)?;
        let settings_hwnd = win::settings_window(m.x, m.y, m.w, m.h).inspect_err(|_| {
            win::destroy(layers.input);
            win::destroy(layers.over);
            win::destroy(layers.popup);
            win::destroy(layers.show);
        })?;
        Self::inside(gfx, st, m, layers, settings_hwnd).inspect_err(|_| {
            win::destroy(settings_hwnd);
            win::destroy(layers.input);
            win::destroy(layers.over);
            win::destroy(layers.popup);
            win::destroy(layers.show);
        })
    }
    fn inside(gfx: &Rc<Gfx>, st: &State, m: &Monitor, layers: win::Layers, settings_hwnd: isize) -> Result<Overlay> {
        let scale = m.scale * st.cfg.general.size.factor();
        let c = &gfx.compositor;
        // Not the topmost layer: live pictures of windows go above it.
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(layers.show), false)? };
        let root = c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let popup_target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(layers.popup), false)? };
        let popup_panels = c.CreateContainerVisual()?;
        popup_target.SetRoot(&popup_panels)?;
        let over_target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(layers.over), false)? };
        let over_panels = c.CreateContainerVisual()?;
        over_target.SetRoot(&over_panels)?;
        let (desks, bars, panels) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let glow = st.pal_on(m.id).accent;
        let edge = st.edge_on(m.id);
        let round = st.look_on(m.id).round;
        let touch = Touch::new(gfx, edge.xy(620.0 * scale, 150.0 * scale), glow.alpha(0.55))?;
        root.Children()?.InsertAtTop(&touch.visual)?;
        let settings_target = unsafe {
            c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(settings_hwnd), false)?
        };
        settings_target.SetRoot(&desks)?;
        root.Children()?.InsertAtTop(&bars)?;
        root.Children()?.InsertAtTop(&panels)?;
        let o = Overlay {
            ctx: Ctx { apps: 0, monitor: m.id, w: m.w as f32 / scale, h: m.h as f32 / scale, zoom: st.scale_on(m.id) },
            m: m.clone(),
            edge,
            round,
            changing_theme: false,
            scale,
            show: layers.show,
            popup: layers.popup,
            over: layers.over,
            input: layers.input,
            drops: Rc::default(),
            gfx: gfx.clone(),
            _target: target,
            _popup_target: popup_target,
            _over_target: over_target,
            settings_hwnd,
            _settings_target: settings_target,
            settings_region: vec![],
            nav_clip: None,
            desk_bounds: None,
            desk_map: DeskMap::default(),
            desks,
            bars,
            panels,
            popup_panels,
            over_panels,
            touch,
            style: GlassStyle::new(gfx, Backdrop::Solid, scale, Self::shadow(st, m.id))?,
            wall: None,
            lens: Lens::new(gfx)?,
            lensed: Cell::new(false),
            bar_thumbs: Thumbs::new(layers.show),
            bar_thumbs_at: None,
            popup_thumbs: Thumbs::new(layers.popup),
            popup_thumbs_at: None,
            strip: None,
            strip_room: None,
            bar: vec![],
            carriers: vec![],
            pop: None,
            neck: None,
            sheet: None,
            desk: None,
            menu: None,
            tip: None,
            cargo: None,
            target: None,
            leaving: vec![],
            fading_drags: vec![],
            shot_flight: None,
            held: None,
            region: vec![],
            side: Side::Here,
            alone: false,
            unseen: false,
            kept_off: false,
            vanished: false,
            hide_at: None,
        };
        win::visible(layers.show, true);
        win::visible(layers.input, true);
        Ok(o)
    }
    pub fn owns_overlay(&self, h: isize) -> bool {
        self.input == h || self.show == h || self.popup == h || self.over == h
    }
    pub fn owns_window(&self, h: isize) -> bool {
        self.owns_overlay(h) || self.settings_hwnd == h
    }
    fn layer_struct(&self) -> win::Layers {
        win::Layers { show: self.show, popup: self.popup, over: self.over, input: self.input }
    }
    fn layer_windows(&self) -> [isize; 4] {
        [self.show, self.popup, self.over, self.input]
    }
    fn layer_container(&self, layer: WindowLayer) -> &ContainerVisual {
        match layer {
            WindowLayer::Bar => &self.panels,
            WindowLayer::Popup => &self.popup_panels,
            WindowLayer::Over => &self.over_panels,
        }
    }
    fn layer_hwnd(&self, layer: WindowLayer) -> isize {
        match layer {
            WindowLayer::Bar => self.show,
            WindowLayer::Popup => self.popup,
            WindowLayer::Over => self.over,
        }
    }
    fn thumbs_mut(&mut self, layer: WindowLayer) -> Option<(&mut Thumbs, &mut Option<Instant>)> {
        match layer {
            WindowLayer::Bar => Some((&mut self.bar_thumbs, &mut self.bar_thumbs_at)),
            WindowLayer::Popup => Some((&mut self.popup_thumbs, &mut self.popup_thumbs_at)),
            WindowLayer::Over => None,
        }
    }
    fn cargo_layer(&self) -> Option<WindowLayer> {
        self.cargo.as_ref().and_then(surface_layer)
    }
    fn layer_state(&self, layer: WindowLayer) -> LayerState {
        let mut active = [&self.pop, &self.sheet, &self.menu, &self.tip, &self.cargo]
            .into_iter()
            .flatten()
            .any(|s| surface_layer(s) == Some(layer));
        if layer == WindowLayer::Bar {
            active |= self.held.is_some() || self.shot_flight.is_some() || !self.fading_drags.is_empty();
        }
        let leaving = self.leaving.iter().any(|l| l.target == SurfaceTarget::Layer(layer));
        let thumbs = match layer {
            WindowLayer::Bar => self.bar_thumbs_at.is_some() || self.bar_thumbs.active(),
            WindowLayer::Popup => self.popup_thumbs_at.is_some() || self.popup_thumbs.active(),
            WindowLayer::Over => false,
        };
        LayerState { active, leaving, thumbs }
    }
    fn sync_windows(&mut self) {
        let layers = self.layer_windows();
        for layer in DISPLAY_LAYERS {
            let hwnd = self.layer_hwnd(layer);
            let want = layer_window_visible(layer, self.side, self.hide_at.is_some(), self.layer_state(layer));
            if want == win::is_visible(hwnd) { continue; }
            if want && matches!(layer, WindowLayer::Popup | WindowLayer::Over) {
                win::ensure_order(&self.m, &layers);
            }
            win::display_layer(hwnd, want);
        }
    }
    fn shadow(st: &State, monitor: isize) -> Shade {
        let look = st.look_on(monitor);
        let pal = st.pal_on(monitor);
        Shade { on: look.shadow, strength: if pal.dark { 1.0 } else { 0.55 }, soft: look.shadow_soft }
    }
    /// The shadow under everything here is harder or softer now.
    pub fn soften(&mut self, st: &State, time: Duration) {
        if self.style.soften(&self.gfx, self.scale, Self::shadow(st, self.m.id)).is_err() {
            return;
        }
        for s in self.bar.iter().map(|b| &b.1).chain([&self.pop, &self.sheet, &self.desk, &self.menu, &self.tip, &self.cargo].into_iter().flatten()) {
            let _ = s.glass.soften(&self.style, time);
            if let Some(nav) = s.page.nav_glass() { let _ = nav.soften(&self.style, time); }
        }
    }
    /// The shadow under everything here comes or goes.
    pub fn shade(&mut self, on: bool, time: Duration) {
        if std::mem::replace(&mut self.style.shaded, on) == on {
            return;
        }
        for s in self.bar.iter().map(|b| &b.1).chain([&self.pop, &self.sheet, &self.desk, &self.menu, &self.tip, &self.cargo].into_iter().flatten()) {
            let _ = s.glass.shade(on, time);
            if let Some(nav) = s.page.nav_glass() { let _ = nav.shade(on, time); }
        }
    }
    /// Pixels of the window as units of the interface.
    pub fn point(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }

    /// Glass made of a blurred picture of the wallpaper; `None` for live blur or a plain colour.
    pub fn restyle(&mut self, st: &State, motion: Motion, solid: bool, wall: Option<&Rc<Bitmap>>) -> Result<()> {
        self.round = st.look_on(self.m.id).round;
        let sh = self.gfx.shared.clone();
        let _scr = st.on_screen(self.m.id);
        let out = sh.with_corners(self.round, || {
            let backdrop = match wall {
                _ if solid => Backdrop::Solid,
                Some(b) => {
                    let l = self.gfx.layer()?;
                    l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(b, p.area(), 0.0, 1.0))?;
                    l.stretch()?;
                    let brush = l.brush().cast()?;
                    self.wall = Some(l);
                    Backdrop::Wallpaper(brush)
                }
                None => Backdrop::Live,
            };
            self.style = GlassStyle::new(&self.gfx, backdrop, self.scale, Self::shadow(st, self.m.id))?;
            let _laid = st.on_panel(self.hosted() == Some(Island::Pill));
            let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, base: self.scale, lens: &self.lens, changing_theme: self.changing_theme, pal: None };
            for s in self.bar.iter_mut().map(|b| &mut b.1).chain([&mut self.pop, &mut self.sheet, &mut self.desk, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten()) {
                s.redo(&cx, &self.style)?;
            }
            self.target = None;
            Ok(())
        });
        self.changing_theme = false;
        out
    }

    /// Keep maximised windows off the bar.
    pub fn reserve(&mut self, st: &State, on: bool) {
        if !on {
            self.forget_strip();
            if st.trial {
                // Sit beside the visible Windows taskbar using the monitor's work area.
                if let Some((wx, wy, ww, wh)) = smooth_platform::util::work_area(self.m.id) {
                    let k = self.scale;
                    if ww > 0 && wh > 0 {
                        self.strip_room = Some(rect(
                            (wx - self.m.x) as f32 / k,
                            (wy - self.m.y) as f32 / k,
                            ww as f32 / k,
                            wh as f32 / k,
                        ));
                    }
                }
            }
            return;
        }
        let ctx = Ctx { zoom: st.scale_on(self.m.id), ..self.ctx };
        let height = (layout::strip(ctx) * self.scale).round() as i32;
        if self.strip.is_none() {
            let Ok(h) = win::strip(&self.m) else { return };
            self.strip = Some(Strip::new(h, win::STRIP));
        }
        if let Some(strip) = &mut self.strip {
            strip.set(&self.m, self.edge, height, st.cfg.general.replace_taskbar);
        }
    }
    pub fn strip_hwnd(&self) -> Option<isize> {
        self.strip.as_ref().map(Strip::hwnd)
    }
    pub fn requery_strip(&self, h: isize) {
        if let Some(strip) = self.strip.as_ref().filter(|s| h == 0 || s.hwnd() == h) {
            strip.requery();
        }
    }
    pub fn strip_placed(&mut self, h: isize) -> bool {
        if !self.strip.as_ref().is_some_and(|s| s.hwnd() == h) { return false; }
        self.refresh_strip_room()
    }
    pub fn refresh_strip_room(&mut self) -> bool {
        let Some(h) = self.strip.as_ref().map(Strip::hwnd) else { return false };
        let mut r = RECT::default();
        if unsafe { GetWindowRect(smooth_platform::util::hwnd(h), &mut r) }.is_err() {
            return false;
        }
        let m = &self.m;
        let (l, t, right, bottom) = (r.left - m.x, r.top - m.y, r.right - m.x, r.bottom - m.y);
        if l < 0 || t < 0 || right > m.w || bottom > m.h || right - l <= 1 || bottom - t <= 1 { return false; }
        let screen = RECT { left: m.x, top: m.y, right: m.x + m.w, bottom: m.y + m.h };
        let bounds = row_bounds(self.edge, screen, r, hidden_taskbar);
        let k = self.scale;
        let room = rect((bounds.left - m.x) as f32 / k, (bounds.top - m.y) as f32 / k,
            (bounds.right - bounds.left) as f32 / k, (bounds.bottom - bounds.top) as f32 / k);
        self.strip_room.replace(room) != Some(room)
    }
    fn row_room(&self) -> Rect {
        self.strip_room.unwrap_or_else(|| rect(0.0, 0.0, self.ctx.w, self.ctx.h))
    }
    /// The part of the monitor the bar needs, down to the edge: `left, top, right, bottom`.
    pub fn area(&self, _st: &State) -> (i32, i32, i32, i32) {
        let (m, h) = (&self.m, ((layout::strip(self.ctx) - layout::MARGIN / 2.0 * self.ctx.zoom) * self.scale).round() as i32);
        match self.edge {
            Edge::Bottom => (m.x, m.y + m.h - h, m.x + m.w, m.y + m.h),
            Edge::Top => (m.x, m.y, m.x + m.w, m.y + h),
            Edge::Left => (m.x, m.y, m.x + h, m.y + m.h),
            Edge::Right => (m.x + m.w - h, m.y, m.x + m.w, m.y + m.h),
        }
    }
    pub fn reset_pictures(&mut self, motion: Motion) {
        self.bar_thumbs.clear();
        self.popup_thumbs.clear();
        self.bar_thumbs = Thumbs::new(self.show);
        self.popup_thumbs = Thumbs::new(self.popup);
        let cargo_layer = self.cargo_layer();
        for layer in [WindowLayer::Bar, WindowLayer::Popup] {
            if cargo_layer == Some(layer) {
                let list = self.wanted_pictures_on(layer);
                let radius = self.picture_corner();
                if let Some((thumbs, at)) = self.thumbs_mut(layer) {
                    *at = None;
                    thumbs.show(&list, radius);
                }
            } else {
                self.pictures_on(layer, motion, self.picture_card_on(layer));
            }
        }
        self.sync_windows();
    }
    pub fn forget_strip(&mut self) {
        self.strip = None;
        self.strip_room = None;
    }

    /// Bring everything on this screen in line with the state.
    pub fn refresh(&mut self, st: &State, motion: Motion, shown: &Shown, dirty: u32) -> Result<()> {
        let dirty = if self.discord_visible() { dirty } else { dirty & !views::topic::DISCORD_TIME };
        let sh = self.gfx.shared.clone();
        self.ctx.zoom = st.scale_on(self.m.id);
        self.round = st.look_on(self.m.id).round;
        let _scr = st.on_screen(self.m.id);
        sh.with_corners(self.round, || self.refresh_inner(st, &sh, motion, shown, dirty))
    }
    fn refresh_inner(&mut self, st: &State, sh: &Rc<smooth_compose::painter::Shared>, motion: Motion, shown: &Shown, dirty: u32) -> Result<()> {
        let margin = layout::margin(self.ctx);
        let mine = |p: &Option<Panel>| p.clone().filter(|p| p.monitor == self.m.id);
        let (mut panel, mut menu, mut tip) = (
            mine(&shown.panel),
            mine(&shown.menu),
            mine(&shown.picker)
                .or_else(|| mine(&shown.app_volume))
                .or_else(|| mine(&shown.tip))
                .filter(|p| tip_visible(&p.what, self.side, shown.desk_off)),
        );
        let room = self.row_room();
        let mut row = Ctx { w: room.w, h: room.h, ..self.ctx };
        let grown = panel.as_ref().and_then(|p| Some((p.grows?, views::size(st, &sh, row, &p.what))));
        // The page of a panel around an island that stays. That is an island like the others then.
        let hosted = panel.as_ref().and_then(|p| Some((p.hosts?, p.what.clone())));
        let _laid = st.on_panel(hosted.as_ref().is_some_and(|h| h.0 == Island::Pill));
        // The others part, and who finds no place is gone for a while. Only without the island itself there would be
        // another way: out of the glass, stopping before the row. Then it stays there.
        let mut beside = hosted.as_ref().is_some_and(|h| self.pop.as_ref().is_some_and(|s| s.hosts() == Some(h.0) && s.beside()));
        let hosted = hosted.and_then(|(i, w)| {
            if !beside {
                let s = views::size(st, &sh, layout::beside(st, row, i), &w);
                if let Some(p) = layout::around(st, &sh, &mut row, i, s) {
                    return Some((i, p));
                }
            }
            beside = true;
            let s = views::size(st, &sh, layout::clear(st, row), &w);
            Some((i, layout::before(st, &sh, &mut row, i, s)?))
        });
        let (mut places, mut host) = match hosted {
            Some((i, (places, page))) => (places, Some((i, page))),
            None => (layout::islands(st, &sh, &mut row, grown), None),
        };
        self.ctx.apps = row.apps;
        for (_, place) in places.iter_mut().chain(host.iter_mut()) {
            *place = place.offset(room.x, room.y);
        }
        // Without its island on this bar a panel has nothing to grow from. It floats.
        let grown = grown.filter(|g| places.iter().any(|p| p.0 == g.0));
        let side = self.edge;
        let start = side.along(room.x, room.y);
        let length = side.along(room.right(), room.bottom());
        let leading = start + margin;
        // Keep the switches under the pointer while a pin changes the length of the bar.
        if let (Some(What::Quick(Quick::Tray)), Some((own, _))) = (panel.as_ref().map(|p| &p.what), grown) {
            let old = self.surface(Slot::Bar(own)).filter(|s| s.what == What::Quick(Quick::Tray));
            if let (Some(old), Some((_, new))) = (old, places.iter().find(|p| p.0 == own)) {
                let shift = side.along(old.rect.x - new.x, old.rect.y - new.y);
                let (dx, dy) = side.xy(shift, 0.0);
                places.retain_mut(|(i, r)| {
                    *r = r.offset(dx, dy);
                    *i == own || (side.along(r.x, r.y) >= leading && side.along(r.right(), r.bottom()) <= length - margin)
                });
            }
        }
        // The same with a page around an island.
        if let (Some(What::Quick(Quick::Tray)), Some((own, page))) = (panel.as_ref().map(|p| &p.what), &mut host) {
            if let Some(old) = self.pop.as_ref().filter(|s| s.what == What::Quick(Quick::Tray) && s.hosts() == Some(*own)) {
                // As far as nobody has to leave.
                let ends = |r: &Rect| (side.along(r.x, r.y), side.along(r.right(), r.bottom()));
                let by = side.along(old.rect.x - page.x, old.rect.y - page.y);
                let own = places.iter().find(|p| p.0 == *own).filter(|_| beside).map(|p| ends(&p.1));
                let (from, to) = ends(page);
                let (low, high) = match own {
                    // The island has to meet it.
                    Some(o) => ((o.1 + layout::ROUND - to).max(leading - from), (o.0 - layout::ROUND - from).min(length - margin - to)),
                    None => {
                        let (first, last) = places.iter().map(|p| ends(&p.1)).fold((from, to), |a, b| (a.0.min(b.0), a.1.max(b.1)));
                        (leading - first, length - margin - last)
                    }
                };
                let (dx, dy) = side.xy(by.min(high).max(low), 0.0);
                *page = page.offset(dx, dy);
                if own.is_none() {
                    places.iter_mut().for_each(|(_, r)| *r = r.offset(dx, dy));
                }
            }
        }
        if self.alone {
            let middle = |r: &mut Rect| *side.along(&mut r.x, &mut r.y) = ((start + length - side.along(r.w, r.h)) / 2.0).round();
            if let Some(p) = places.iter_mut().find(|p| p.0 == Island::Pill) {
                middle(&mut p.1);
            }
            if let Some((Island::Pill, page)) = &mut host {
                middle(page);
            }
        }
        if let Some((i, x)) = shown.held {
            if let Some(p) = places.iter_mut().find(|p| p.0 == i) {
                let r = &mut p.1;
                *side.along(&mut r.x, &mut r.y) = x - side.along(r.w, r.h) / 2.0;
            }
        }
        if let Some(p) = &mut panel {
            p.follow(&places);
        }
        if let Some(p) = &mut menu {
            p.follow(&places);
        }
        if let Some(p) = &mut tip {
            p.follow(&places);
        }
        // What there is between the island and the panel beside it, and how far the island reaches out to that.
        self.neck = host.filter(|_| beside).and_then(|(i, page)| Some((places.iter().find(|p| p.0 == i)?.1, page))).map(|(own, page)| match side {
            Edge::Left => rect(own.right(), own.y, page.x - own.right(), own.h),
            Edge::Right => rect(page.right(), own.y, own.x - page.right(), own.h),
            Edge::Top => rect(own.x, own.bottom(), own.w, page.y - own.bottom()),
            Edge::Bottom => rect(own.x, page.bottom(), own.w, own.y - page.bottom()),
        });
        let neck = self.neck.map(|n| (side.along(n.h, n.w) + layout::ROUND) * if side.far() { -1.0 } else { 1.0 });
        let edge = side.xy(0.5, if side.far() { 1.0 } else { 0.0 });
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, base: self.scale, lens: &self.lens, changing_theme: self.changing_theme, pal: None };
        let size = (self.m.w as f32, self.m.h as f32);
        let first = self.bar.is_empty();
        let unseen = std::mem::take(&mut self.unseen);

        // One that arrives grows out of the gap while the others make room, all on one spring.
        let arrives = !first && places.iter().any(|p| !self.bar.iter().any(|b| b.0 == p.0));
        // Growing swings a little, going back does not. Whoever makes room moves the same way as the one
        // that grows, or they would run into each other.
        let grows = places.iter().any(|(i, r)| self.bar.iter().any(|(b, s)| b == i && (r.w > s.rect.w || r.h > s.rect.h)));
        // An app that opens or closes: its icon, the others and all the glass go gently together.
        let long = |r: &Rect| side.along(r.w, r.h);
        let apps = |(i, r): &(Island, Rect)| *i == Island::Apps && self.bar.iter().any(|(b, s)| b == i && (long(r) - long(&s.rect)).abs() > 0.5);
        let one = if panel.is_none() && !arrives && places.iter().any(apps) {
            motion.apps()
        } else if panel.is_some() || grows {
            motion.panel()
        } else {
            motion.retreat()
        };
        let was: Vec<(Island, Rect)> = if arrives {
            let (now, k) = (Instant::now(), 1.0 / self.scale);
            // An island with a window around it reaches as far as that does.
            let around = |i| self.pop.iter().chain(self.leaving.iter().map(|l| &l.surface)).find(|s| s.hosts() == Some(i));
            self.bar.iter().map(|(i, s)| (*i, px(around(*i).unwrap_or(s).glass.shape(now).rect, k))).collect()
        } else {
            vec![]
        };
        // An island that stayed on its panel and now becomes one goes on from there, and has glass of its own again.
        if let Some((i, _)) = grown {
            if let Some(s) = self.pop.take_if(|s| s.hosts() == Some(i)) {
                s.fade_page(&cx)?;
                self.leaving.push(Leaving { surface: s, carrier: None, target: SurfaceTarget::Layer(WindowLayer::Bar) });
            }
            for l in self.leaving.iter_mut().filter(|l| l.surface.hosts() == Some(i)) {
                if let Some((_, own)) = self.bar.iter().find(|b| b.0 == i) {
                    own.glass.move_to(l.surface.glass.shape(Instant::now()), None)?;
                }
                l.surface.part(motion.content_out())?;
            }
        }
        let mut old = std::mem::take(&mut self.bar);
        for (i, r) in &places {
            let what = panel.as_ref().map(|p| &p.what).filter(|_| grown.is_some_and(|(owner, _)| owner == *i)).cloned().unwrap_or(What::Island(*i));
            match old.iter().position(|b| b.0 == *i) {
                Some(k) => {
                    let (_, mut s) = old.remove(k);
                    let held = shown.held.is_some_and(|h| h.0 == *i);
                    let opens = matches!(s.what, What::Island(_)) && !matches!(what, What::Island(_));
                    s.reach(side.xy(0.0, neck.filter(|_| host.is_some_and(|h| h.0 == *i)).unwrap_or(0.0)));
                    s.update(&cx, &self.style, &what, *r, dirty, one.filter(|_| !held && !unseen))?;
                    if opens && *i == Island::Apps {
                        // The icons are gone, and they come back in their usual size.
                        self.lensed.set(false);
                        self.lens.strength(0.0, motion.popover())?;
                    }
                    if opens || held {
                        s.glass.lift_axis(0.0, motion.feedback(), side.vertical())?;
                        // Panels lie above the other islands.
                        if let Some((_, c)) = self.carriers.iter().find(|c| c.0 == *i) {
                            self.bars.Children()?.Remove(&c.visual)?;
                            self.bars.Children()?.InsertAtTop(&c.visual)?;
                        }
                    }
                    if *i == Island::Apps {
                        s.page.turn(&cx.inside(s.zoom), panel.as_ref().is_some_and(|p| p.what == What::Start))?;
                    }
                    self.bar.push((*i, s));
                }
                None => {
                    let s = Surface::new(&cx, &self.style, size, &what, *r, edge, 0.0)?;
                    let c = Carrier::new(&self.gfx, &s.glass)?;
                    self.bars.Children()?.InsertAtTop(&c.visual)?;
                    if first || !self.side.shows(*i) {
                        c.stow()?;
                        s.glass.show()?;
                    } else {
                        let along = layout::sprout_along(&was, &places, *i, side.vertical(), st.cfg.bar.gap * self.ctx.zoom);
                        // A panel without an island comes out of the edge.
                        let across = if matches!(what, What::Island(_)) {
                            side.along(r.cy(), r.cx())
                        } else if side.far() {
                            side.along(r.bottom(), r.right())
                        } else {
                            side.along(r.y, r.x)
                        };
                        let (x, y) = side.xy(along, across);
                        s.glass.grow_in((x * self.scale, y * self.scale), one.filter(|_| !unseen), motion.popover())?;
                    }
                    self.carriers.push((*i, c));
                    self.bar.push((*i, s));
                }
            }
        }
        for (i, s) in old {
            s.glass.pop_out(motion.popover())?;
            let c = self.carriers.iter().position(|c| c.0 == i).map(|k| self.carriers.remove(k).1);
            self.leaving.push(Leaving { surface: s, carrier: c, target: SurfaceTarget::Layer(WindowLayer::Bar) });
        }

        if first {
            self.carry(st, motion, None, |i| self.side.shows(i).then_some(true));
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, base: self.scale, lens: &self.lens, changing_theme: self.changing_theme, pal: None };

        // What floats: at most one popover, one sheet, one menu, one tooltip.
        let floating = |p: &Option<Panel>, sheet: bool| p.clone().filter(|p| grown.is_none() && in_the_middle(&p.what) == sheet);
        let apps = places.iter().find(|i| i.0 == Island::Apps && st.cfg.bar.magnify && grown.is_none_or(|g| g.0 != i.0)).map(|i| i.1);
        let picker = mine(&shown.picker);
        let rect_of = |p: &Panel| {
            let s = views::size(st, &sh, cx.ctx, &p.what);
            match &p.what {
                What::Settings(_) => layout::settings_desk(st, cx.ctx, s, (0.0, 0.0)),
                w if in_the_middle(w) => layout::middle(cx.ctx, s),
                What::Menu(_) => layout::by_button(st, cx.ctx, p.from, s, 7.0),
                _ if host.is_some() && panel.as_ref().is_some_and(|q| q.what == p.what) => host.unwrap().1,
                // Magnified apps reach above the bar.
                What::Tip(_) if picker.as_ref() == Some(p) => layout::above(st, cx.ctx, p.from, s, 9.0),
                What::Tip(_) | What::SettingsTip(..) | What::AppVolume => {
                    let gap = if apps.is_some_and(|a| a.contains(p.from.cx(), p.from.cy())) { 9.0 + 10.0 * cx.ctx.zoom } else { 9.0 };
                    match p.row_tip {
                        Some(panel) => layout::by_row(st, cx.ctx, panel, p.from, s, gap),
                        None => layout::by_button(st, cx.ctx, p.from, s, gap),
                    }
                }
                w if panel_owner(st, w).is_some() => {
                    let depth = places.iter().map(|(_, r)| side.along(r.h, r.w)).fold(0.0, f32::max);
                    layout::popover_clear(st, cx.ctx, p.from, s, depth)
                }
                _ => layout::above(st, cx.ctx, p.from, s, 10.0),
            }
        };
        let popup_origin = |p: &Panel| {
            if in_the_middle(&p.what) || picker.as_ref() == Some(p) {
                return None;
            }
            // Menus at an empty point keep the click as their origin.
            let from = matches!(p.what, What::Menu(_)) || p.from.w > 0.0 && p.from.h > 0.0;
            from.then(|| within(rect_of(p), p.from.cx(), p.from.cy())).map(|(x, y)| (x * cx.base, y * cx.base))
        };
        let one = one.filter(|_| !unseen && !first);
        if self.pop.as_ref().is_some_and(|s| s.hosts() != host.map(|h| h.0) || host.is_some() && s.beside() != beside) {
            // From one that hosts an island to one that does not, or another one: not the same glass.
            let s = self.pop.take().unwrap();
            Self::retire_surface(&mut self.leaving, &cx, motion, s, one)?;
        }
        let before = [self.picture_card_on(WindowLayer::Bar), self.picture_card_on(WindowLayer::Popup)];
        let desk = mine(&shown.desk).filter(|_| !shown.desk_off);
        let slots = [
            (&mut self.desk, desk, (0.5, 0.5)),
            (&mut self.pop, floating(&panel, false), edge),
            (&mut self.sheet, floating(&panel, true), (0.5, 0.5)),
            (&mut self.menu, menu, (0.0, 0.0)),
            (&mut self.tip, tip, edge),
        ];
        for (slot, want, anchor) in slots {
            // A confirmation opened by a menu item, a hint at a new origin, or a popup changing display window
            // gets a fresh surface in its target layer rather than teleporting the old one across windows.
            if let (Some(old), Some(next)) = (slot.as_ref(), want.as_ref()) {
                let hosted = old.hosts().is_some();
                let layer_changed = surface_target(&old.what, hosted) != surface_target(&next.what, hosted);
                let menu = matches!(next.what, What::Menu(_));
                let hint = matches!(next.what, What::Tip(_)) && old.popup_origin.is_some() && next.row_tip.is_none();
                let changes_tip_style = old.what.is_settings_tip() != next.what.is_settings_tip();
                if layer_changed || changes_tip_style || old.row_tip != next.row_tip.is_some() || (menu || hint) && old.what != next.what && (menu || old.popup_origin != popup_origin(next)) {
                    let s = slot.take().unwrap();
                    Self::retire_surface(&mut self.leaving, &cx, motion, s, one)?;
                }
            }
            match (slot.as_mut(), want) {
                (Some(s), Some(p)) => {
                    let r = rect_of(&p);
                    if s.hosts().is_none() {
                        s.popup_origin = popup_origin(&p);
                    }
                    // With an island on it, its neighbours move along.
                    let on = if s.hosts().is_some() { one } else { motion.follow().filter(|_| s.what == p.what || p.what.is_settings_tip() || s.row_tip).or(motion.panel()) };
                    s.update(&cx, &self.style, &p.what, r, dirty, on)?;
                }
                (None, Some(p)) => {
                    let r = rect_of(&p);
                    let island = host.filter(|h| h.1 == r).map(|h| h.0);
                    let carrier = self.carriers.iter().find(|c| Some(c.0) == island);
                    let head = carrier.filter(|_| !beside).map_or(0.0, |c| if side.far() { -layout::head(cx.ctx, c.0) } else { layout::head(cx.ctx, c.0) });
                    let mut s = Surface::new(&cx, &self.style, size, &p.what, r, anchor, head)?;
                    s.row_tip = p.row_tip.is_some();
                    if let (Some((i, c)), Some((_, own))) = (carrier, self.bar.iter().find(|b| Some(b.0) == island)) {
                        s.host(*i, beside);
                        // It lies flat on the panel.
                        own.glass.lift_axis(0.0, motion.feedback(), side.vertical())?;
                        // One that is just going back turns around.
                        let now = Instant::now();
                        let old = self.leaving.iter().rposition(|l| l.surface.hosts() == Some(*i)).map(|k| self.leaving.remove(k).surface);
                        let from = old.as_ref().map_or(own.glass.shape(now), |o| o.glass.shape(now));
                        if let Some(o) = old {
                            c.visual.Children()?.Remove(&o.glass.root)?;
                        }
                        // Under what is on the island and, on the way out, under the other islands too.
                        // Both go over the edge together.
                        c.visual.Children()?.InsertAtBottom(&s.glass.root)?;
                        self.bars.Children()?.Remove(&c.visual)?;
                        self.bars.Children()?.InsertAtBottom(&c.visual)?;
                        s.unfold(&cx, from, one)?;
                        if beside {
                            let n = match side {
                                Edge::Left => 0,
                                Edge::Top => 1,
                                Edge::Right => 2,
                                Edge::Bottom => 3,
                            };
                            own.glass.join(&s.glass, n, side.along(own.rect.h, own.rect.w) * self.scale, (1.5 * self.scale).ceil())?;
                        }
                        *slot = Some(s);
                        continue;
                    }
                    let container = match surface_target(&p.what, false) {
                        SurfaceTarget::Desk => &self.desks,
                        SurfaceTarget::Layer(WindowLayer::Bar) => &self.panels,
                        SurfaceTarget::Layer(WindowLayer::Popup) => &self.popup_panels,
                        SurfaceTarget::Layer(WindowLayer::Over) => &self.over_panels,
                    };
                    container.Children()?.InsertAtTop(&s.glass.root)?;
                    s.popup_origin = popup_origin(&p);
                    let at = if anchor == (0.5, 0.5) {
                        (r.cx(), r.cy())
                    } else if side.vertical() {
                        (if side.far() { r.right() } else { r.x }, p.from.cy())
                    } else {
                        (p.from.cx(), if side.far() { r.bottom() } else { r.y })
                    };
                    s.show_popup(motion, (at.0 * self.scale, at.1 * self.scale))?;
                    *slot = Some(s);
                }
                (Some(_), None) => {
                    let s = slot.take().unwrap();
                    Self::retire_surface(&mut self.leaving, &cx, motion, s, one)?;
                }
                (None, None) => {}
            }
        }
        // Wherever the island goes meanwhile, the glass goes back to it. If it has gone too, for want of room, they go
        // together.
        for l in &mut self.leaving {
            let Some(i) = l.surface.hosts() else { continue };
            match places.iter().find(|p| p.0 == i) {
                Some((_, r)) => l.surface.fold(&cx, *r, one)?,
                None => l.surface.vanish(motion.popover())?,
            }
        }
        self.frame()?;
        if let Some(res) = self.haul_inner(st, motion, shown.cargo.as_ref(), dirty) {
            res?;
        }
        // Check the release frame too: several input events can precede one repaint.
        for l in &self.leaving {
            let Some(id) = &l.surface.melting_pin else { continue };
            if motion.reduced || !matches!(&shown.panel, Some(p) if p.what == What::Start)
                || st.folder.is_some() || st.letters || !st.draft(Field::Search).is_empty()
                || st.lifted.as_ref() == Some(id) || views::start::is_pinned(st, id) {
                l.surface.glass.hide()?;
            }
        }
        let cargo_layer = self.cargo_layer();
        for (layer, prev) in [WindowLayer::Bar, WindowLayer::Popup].into_iter().zip(before) {
            if cargo_layer != Some(layer) {
                self.pictures_on(layer, motion, prev);
            }
        }
        self.position_settings(shown.desk_at)?;
        self.mask(st);
        self.sync_windows();
        Ok(())
    }
    /// Islands have glass of their own, except while they lie on that of a panel.
    fn frame(&self) -> Result<()> {
        let hosted = |i, beside| self.pop.iter().chain(self.leaving.iter().map(|l| &l.surface)).any(|s| s.hosts() == Some(i) && s.beside() == beside);
        self.bar.iter().try_for_each(|(i, s)| {
            if s.glass.joined() && !hosted(*i, true) {
                s.glass.unjoin()?;
            }
            s.page.lies.set(hosted(*i, false));
            s.glass.frame(!s.page.lies.get())
        })
    }
    /// The island that lies on the open panel, if any.
    pub fn hosted(&self) -> Option<Island> {
        self.pop.as_ref()?.hosts()
    }

    // Move the HWND, not the contents of the compositor. The local coordinate
    // system stays fixed, so dragging does not repaint or rebuild any controls.
    pub fn position_settings(&mut self, at: Option<(i32, i32, f32)>) -> Result<()> {
        let Some(s) = &self.desk else { return Ok(()) };
        let area = s.settings_bounds(self.scale);
        let rail = px(s.rect, self.scale);
        let (x, y, z) = at.unwrap_or((self.m.x + rail.x as i32, self.m.y + rail.y as i32, 1.0));
        let map = DeskMap { dx: 4.0 - (area.x * z).round(), dy: 4.0 - (area.y * z).round(), z };
        let bounds = (x - map.x(rail.x), y - map.y(rail.y), (area.w * z).ceil() as i32 + 8, (area.h * z).ceil() as i32 + 8);
        if self.desk_map != map {
            use windows_numerics::Vector3;
            self.desks.SetScale(Vector3 { X: z, Y: z, Z: 1.0 })?;
            self.desks.SetOffset(Vector3 { X: map.dx, Y: map.dy, Z: 0.0 })?;
            self.desk_map = map;
        }
        if self.desk_bounds != Some(bounds) {
            win::place_settings(self.settings_hwnd, bounds)?;
            self.desk_bounds = Some(bounds);
        }
        Ok(())
    }

    pub fn desk_screen_rect(&self, r: Rect) -> Rect {
        let (x, y, _, _) = self.desk_bounds.unwrap_or_default();
        let k = self.scale * self.desk_map.z;
        rect(x as f32 + self.desk_map.dx + r.x * k, y as f32 + self.desk_map.dy + r.y * k, r.w * k, r.h * k)
    }

    /// The picture of a carried window, if any of it is on this screen.
    fn card(&self, c: &Cargo) -> Option<Rect> {
        let r = c.bounds((self.m.x, self.m.y), self.scale);
        (r.right() > 0.0 && r.x < self.ctx.w && r.bottom() > 0.0 && r.y < self.ctx.h).then_some(r)
    }
    pub fn concerns(&self, c: &Cargo) -> bool {
        c.to.is_some_and(|l| l.monitor == self.m.id) || self.card(c).is_some()
    }
    fn queue_leaving(leaving: &mut Vec<Leaving>, s: Surface, target: SurfaceTarget) {
        if s.glass.leaving() {
            leaving.push(Leaving { surface: s, carrier: None, target });
        } else {
            let _ = s.glass.root.Parent().and_then(|p| p.Children()).and_then(|k| k.Remove(&s.glass.root));
        }
    }
    fn retire_surface(leaving: &mut Vec<Leaving>, cx: &Cx, motion: Motion, s: Surface, one: Option<Spring>) -> Result<()> {
        let hosted = s.hosts().is_some();
        let target = surface_target(&s.what, hosted);
        if hosted {
            s.fade_page(cx)?;
            s.glass.hide_after(back(one));
        } else {
            s.hide_popup(motion)?;
        }
        Self::queue_leaving(leaving, s, target);
        Ok(())
    }
    /// The pointer moves with a window, or without one again. Screens next to each other each show
    /// their part of the picture.
    pub fn haul(&mut self, st: &State, motion: Motion, cargo: Option<&Cargo>, dirty: u32) -> Result<()> {
        if let Some(out) = self.haul_inner(st, motion, cargo, dirty) {
            self.sync_windows();
            out
        } else {
            Ok(())
        }
    }
    fn haul_inner(&mut self, st: &State, motion: Motion, cargo: Option<&Cargo>, dirty: u32) -> Option<Result<()>> {
        // Use the very same card at button-up, even if the last move hasn't been painted yet.
        // Its coordinates are independent of Start's bounds, body clip and scroll range.
        let melt = st.pin_melt.as_ref().filter(|m| cargo.is_none() && !motion.reduced
            && !self.leaving.iter().any(|l| l.surface.melting_pin.as_ref() == Some(&m.app)));
        let released = melt.map(|m| Cargo::pin(m.at));
        let cargo = cargo.or(released.as_ref());
        if cargo.is_none() && self.cargo.is_none() && self.target.is_none() {
            return None;
        }
        let sh = self.gfx.shared.clone();
        let _scr = st.on_screen(self.m.id);
        let out = sh.with_corners(self.round, || {
            let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, base: self.scale, lens: &self.lens, changing_theme: self.changing_theme, pal: None };
            let size = (self.m.w as f32, self.m.h as f32);
            let card = cargo.and_then(|c| Some((if c.app { What::Lifted } else { What::Carried(c.win) }, self.card(c)?)));
            match (self.cargo.as_mut(), &card) {
                (Some(s), Some((what, r))) => s.update(&cx, &self.style, what, *r, if melt.is_some() { 0 } else { dirty }, None)?,
                (None, Some((what, r))) => {
                    // At once: it takes the place of what the pointer was on.
                    let s = Surface::new(&cx, &self.style, size, what, *r, (0.0, 0.0), 0.0)?;
                    let layer = popup_layer(what);
                    self.layer_container(layer).Children()?.InsertAtTop(&s.glass.root)?;
                    s.glass.show()?;
                    if let Some((thumbs, _)) = self.thumbs_mut(layer) {
                        thumbs.still();
                    }
                    self.cargo = Some(s);
                }
                (Some(_), None) => {
                    let s = self.cargo.take().unwrap();
                    let layer = popup_layer(&s.what);
                    let out = if st.cargo_instant.take() || melt.is_some() { Duration::ZERO } else { motion.popover() };
                    s.glass.pop_out(out)?;
                    Self::queue_leaving(&mut self.leaving, s, SurfaceTarget::Layer(layer));
                    if let Some((thumbs, _)) = self.thumbs_mut(layer) {
                        thumbs.clear();
                    }
                }
                (None, None) => {}
            }
            if let Some(m) = melt {
                if let Some(mut s) = self.cargo.take() {
                    let layer = popup_layer(&s.what);
                    s.release_pin(&m.app, motion)?;
                    Self::queue_leaving(&mut self.leaving, s, SurfaceTarget::Layer(layer));
                    if let Some((thumbs, _)) = self.thumbs_mut(layer) {
                        thumbs.clear();
                    }
                }
            } else if let Some(layer) = self.cargo_layer() {
                let list = self.wanted_pictures_on(layer);
                let radius = self.picture_corner();
                if let Some((thumbs, at)) = self.thumbs_mut(layer) {
                    *at = None;
                    thumbs.show(&list, radius);
                }
            }

            let k = self.scale;
            let to = cargo.and_then(|c| c.to).filter(|l| l.monitor == self.m.id).map(|l| l.seen.offset(-self.m.x as f32, -self.m.y as f32).inset(3.0 * k, 3.0 * k));
            match (to, &self.target) {
                (Some(to), t) => {
                    if t.is_none() {
                        let accent = st.pal_on(self.m.id).accent;
                        let f = [Frame::new(&self.gfx, size, (2.0 * k).round(), accent)?, Frame::new(&self.gfx, size, 0.0, accent.alpha(0.12))?];
                        for f in &f {
                            self.panels.Children()?.InsertAtBottom(&f.visual)?;
                        }
                        self.target = Some(f);
                    }
                    for f in self.target.iter().flatten() {
                        // It opens out of the picture.
                        if let (None, Some((_, r))) = (f.at(), &card) {
                            f.go(px(*r, k), 15.0 * k, None, motion.popover())?;
                        }
                        f.go(to, 11.0 * k, motion.follow(), motion.popover())?;
                    }
                }
                (None, Some(t)) => {
                    for f in t {
                        f.hide(motion.popover())?;
                    }
                }
                (None, None) => {}
            }
            Ok(())
        });
        Some(out)
    }
    /// The open popover and what is between it and the edge, on the desktop.
    pub fn nest(&self, _st: &State) -> Option<Rect> {
        let r = self.pop.as_ref()?.rect;
        let room = self.row_room();
        let r = match self.edge {
            Edge::Bottom => rect(r.x, r.y, r.w, room.bottom() - r.y),
            Edge::Top => rect(r.x, room.y, r.w, r.bottom() - room.y),
            Edge::Left => rect(room.x, r.y, r.right() - room.x, r.h),
            Edge::Right => rect(r.x, r.y, room.right() - r.x, r.h),
        };
        Some(px(r, self.scale).offset(self.m.x as f32, self.m.y as f32))
    }
    /// Live pictures of windows belong to the compositor, not to our glass, so they are placed by hand.
    /// They ride on the card they belong to: `before` is the one that was open until now.
    fn pictures_on(&mut self, layer: WindowLayer, motion: Motion, before: Option<Card>) {
        let list = self.wanted_pictures_on(layer);
        let now = self.picture_card_on(layer);
        let sheet_here = self.sheet.as_ref().is_some_and(|s| surface_layer(s) == Some(layer));
        let radius = self.picture_corner();
        let k = self.scale;
        let Some((thumbs, thumbs_at)) = self.thumbs_mut(layer) else { return };
        if sheet_here && before.is_some() {
            thumbs.clear();
        }
        if !sheet_here && now.as_ref().map(|c| &c.0) != before.as_ref().map(|c| &c.0) {
            *thumbs_at = None;
            match (&before, &now) {
                // The card shrinks into what it came out of.
                (Some((_, _, Some(to))), None) => return thumbs.leave(Some(*to), motion.feedback(), motion.popover()),
                (Some(_), Some(_)) => thumbs.leave(None, None, motion.content_out()),
                _ => thumbs.drop_shown(),
            }
            let (way, on, time, delay) = match (&before, &now) {
                (None, Some((_, _, Some((x, y))))) => (Way::Point(*x, *y), motion.feedback(), motion.popover(), Duration::ZERO),
                (Some((_, a, _)), Some((_, b, _))) => (Way::Shift((a.x - b.x) * k, (a.y - b.y) * k), motion.panel(), motion.content_in(), motion.content_out()),
                _ => (Way::Shift(0.0, 0.0), None, Duration::ZERO, Duration::ZERO),
            };
            if list.is_empty() || thumbs.enter(&list, radius, way, on, time, delay) {
                return;
            }
        }
        if list.is_empty() {
            thumbs.drop_shown();
            *thumbs_at = None;
        } else {
            let at = Instant::now() + if sheet_here { motion.content_out() / 2 } else { motion.popover() };
            // A stream of updates should not keep pushing the first frame back.
            *thumbs_at = Some(thumbs_at.map_or(at, |pending| pending.min(at)));
        }
    }
    /// The card with pictures of windows that is open on `layer`.
    fn picture_card_on(&self, layer: WindowLayer) -> Option<Card> {
        self.pop
            .as_ref()
            .filter(|s| s.hosts().is_none() && surface_layer(s) == Some(layer) && matches!(s.what, What::Windows(_)))
            .map(|s| (s.what.clone(), s.rect, s.popup_origin))
    }
    fn picture_corner(&self) -> f32 {
        let sh = self.gfx.shared.clone();
        sh.with_corners(self.round, || sh.glass_corner(9.0 * self.scale))
    }
    fn wanted_pictures_on(&self, layer: WindowLayer) -> Vec<(isize, Rect)> {
        let k = self.scale;
        [&self.sheet, &self.pop, &self.cargo]
            .into_iter()
            .flatten()
            .filter(|s| surface_layer(s) == Some(layer))
            .flat_map(|s| s.page.out.thumbs.iter().map(move |(h, r)| (*h, px(r.offset(s.rect.x, s.rect.y), k))))
            .collect()
    }

    /// Take clicks exactly where there is glass.
    fn mask(&mut self, st: &State) {
        self.drops.publish(self, st, self.kept_off);
        let k = self.scale;
        let mut v: Vec<_> = vec![];
        if self.side != Side::Here && !self.kept_off {
            // A thread at the edge brings the bar back.
            let strip = (2.0 * k).round().max(2.0) as i32;
            let (w, h) = (self.m.w, self.m.h);
            v.push(match self.edge {
                Edge::Top => (0, 0, w, strip, 0),
                Edge::Bottom => (0, h - strip, w, h, 0),
                Edge::Left => (0, 0, strip, h, 0),
                Edge::Right => (w - strip, 0, w, h, 0),
            });
        }
        let resting: Vec<Rect> = self.bar.iter().filter(|b| self.side.shows(b.0) && matches!(b.1.what, What::Island(_))).map(|b| b.1.rect).collect();
        for r in resting {
            let r = px(self.to_the_edge(st, r), k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        if let Some(n) = self.neck {
            // Also what the round end of the island and the line of the panel leave.
            let r = px(rect(n.x - 24.0, n.y, n.w + 48.0, n.h), k);
            let r = if self.edge.vertical() { r } else { px(rect(n.x, n.y - 24.0, n.w, n.h + 48.0), k) };
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        let mut settings = Vec::new();
        self.nav_clip = None;
        for s in self.bar.iter().filter(|b| self.side.shows(b.0)).map(|b| &b.1).chain([&self.pop, &self.sheet, &self.desk, &self.menu].into_iter().flatten()) {
            let v = if matches!(s.what, What::Settings(_)) { &mut settings } else { &mut v };
            let mut area = s.full(s.rect);
            if s.page.nav_glass().is_some() {
                let r = px(rect(area.x + s.page.nav_left() * s.zoom, area.y, s.page.nav_width() * s.zoom, area.h), k);
                let radius = views::settings::nav_radius(st, self.m.id) * s.zoom;
                let left = r.x as i32;
                v.push((left, r.y as i32, r.right() as i32, r.bottom() as i32, (radius * k) as i32));
                area.cut_left(views::settings::inset(area.w / s.zoom, area.h / s.zoom) * s.zoom);
            }
            let r = px(area, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (views::radius_on(st, self.m.id, &s.what, r.w.min(r.h) / k, s.zoom) * k) as i32));
        }
        for region in &mut settings {
            *region = self.desk_map.clip(*region);
        }
        if !settings.is_empty() && settings != self.settings_region {
            win::region(self.settings_hwnd, &settings);
            if self.settings_region.is_empty() {
                win::visible(self.settings_hwnd, true);
            }
            self.settings_region = settings;
        }
        if v != self.region {
            win::region(self.input, &v);
            self.region = v;
        }
    }

    /// The part between the middle of an island and the edge of the screen. It belongs to the island
    /// too: the edge is easy to hit, and the pointer is there when it has called the bar.
    pub(crate) fn to_the_edge(&self, _st: &State, r: Rect) -> Rect {
        let room = self.row_room();
        match self.edge {
            Edge::Bottom => rect(r.x, r.cy(), r.w, room.bottom() - r.cy()),
            Edge::Top => rect(r.x, room.y, r.w, r.cy() - room.y),
            Edge::Left => rect(room.x, r.y, r.cx() - room.x, r.h),
            Edge::Right => rect(r.cx(), r.y, room.right() - r.cx(), r.h),
        }
    }

    /// The places whose list changed under its chrome since anyone asked.
    pub fn swapped(&mut self) -> Vec<Slot> {
        let mut out = vec![];
        for (i, s) in &mut self.bar {
            if std::mem::take(&mut s.swapped) {
                out.push(Slot::Bar(*i));
            }
        }
        for (slot, s) in [(Slot::Pop, &mut self.pop), (Slot::Sheet, &mut self.sheet), (Slot::Desk, &mut self.desk), (Slot::Menu, &mut self.menu)] {
            if let Some(s) = s {
                if std::mem::take(&mut s.swapped) {
                    out.push(slot);
                }
            }
        }
        for s in [&mut self.tip, &mut self.cargo].into_iter().flatten() {
            s.swapped = false;
        }
        out
    }
    pub fn surface(&self, s: Slot) -> Option<&Surface> {
        match s {
            Slot::Menu => self.menu.as_ref(),
            Slot::Sheet => self.sheet.as_ref(),
            Slot::Desk => self.desk.as_ref(),
            Slot::Pop => self.pop.as_ref(),
            Slot::Bar(i) => self.bar.iter().find(|b| b.0 == i).map(|b| &b.1),
        }
    }
    /// Do something to a surface that may paint.
    pub fn with<R>(&mut self, st: &State, motion: Motion, s: Slot, f: impl FnOnce(&Cx, &mut Surface) -> R) -> Option<R> {
        let sh = self.gfx.shared.clone();
        let _scr = st.on_screen(self.m.id);
        let _laid = st.on_panel(self.hosted() == Some(Island::Pill));
        sh.with_corners(self.round, || {
            let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, base: self.scale, lens: &self.lens, changing_theme: self.changing_theme, pal: None };
            let surface = match s {
                Slot::Menu => self.menu.as_mut(),
                Slot::Sheet => self.sheet.as_mut(),
                Slot::Desk => self.desk.as_mut(),
                Slot::Pop => self.pop.as_mut(),
                Slot::Bar(i) => self.bar.iter_mut().find(|b| b.0 == i).map(|b| &mut b.1),
            }?;
            let before = surface.page.nav_width();
            let pal = st.pal_for(self.m.id, &surface.what);
            let result = f(&cx.inside(surface.zoom).with_pal(pal), surface);
            if surface.page.nav_width() != before {
                self.mask(st);
            }
            Some(result)
        })
    }
    /// What is at a point, from the top layer down.
    pub fn hit(&self, st: &State, x: f32, y: f32) -> Option<(Slot, Option<Place>)> {
        // As if it were on the middle line of the island.
        let level = |f: &Surface| if self.edge.vertical() { f.within(f.rect.cx(), y) } else { f.within(x, f.rect.cy()) };
        let at_edge = |f: &Surface| self.to_the_edge(st, f.rect).contains(x, y).then(|| level(f));
        // An island lies on the panel that is around it.
        if let Some((own, f)) = self.hosted().filter(|_| self.menu.is_none()).and_then(|i| Some((Slot::Bar(i), self.surface(Slot::Bar(i))?))) {
            let neck = || self.neck.filter(|n| n.contains(x, y)).map(|_| level(f));
            if let Some(p) = f.local(x, y).or_else(|| at_edge(f)).or_else(neck).and_then(|(x, y)| f.page.hit(x, y)) {
                return Some((own, Some(p)));
            }
            // The others lie above it too: something on them may reach over it.
            let other = self.bar.iter().filter(|b| Slot::Bar(b.0) != own && self.side.shows(b.0)).find_map(|(i, f)| Some((Slot::Bar(*i), f.page.hit(f.local(x, y)?.0, f.local(x, y)?.1))));
            if other.is_some() {
                return other;
            }
        }
        // Most pointer moves in settings have no higher surface. Do not
        // allocate a sorted list of islands for each of those messages.
        if self.menu.is_none() && self.sheet.is_none() && self.pop.is_none() {
            if let Some(desk) = &self.desk {
                if let Some((u, v)) = desk.local(x, y) {
                    if self.bar.iter().all(|(_, s)| matches!(s.what, What::Island(_))) {
                        return Some((Slot::Desk, desk.page.hit(u, v)));
                    }
                }
            }
        }
        let mut slots = vec![Slot::Menu, Slot::Sheet, Slot::Pop];
        // An open panel covers its neighbours.
        let (open, rest): (Vec<_>, Vec<_>) = self.bar.iter().filter(|b| self.side.shows(b.0)).partition(|b| !matches!(b.1.what, What::Island(_)));
        slots.extend(open.into_iter().map(|b| Slot::Bar(b.0)));
        slots.push(Slot::Desk);
        slots.extend(rest.into_iter().map(|b| Slot::Bar(b.0)));
        slots.into_iter().find_map(|s| {
            let f = self.surface(s)?;
            let below = || matches!(f.what, What::Island(_)).then(|| at_edge(f)).flatten();
            let (lx, ly) = f.local(x, y).or_else(below)?;
            Some((s, f.page.hit(lx, ly)))
        })
    }
    pub fn spot(&self, s: Slot, p: Place) -> Option<(&Spot, Rect)> {
        let f = self.surface(s)?;
        Some((f.page.spot(p)?, f.outer(f.page.place(p)?)))
    }
    pub fn body_point(&self, s: Slot, x: f32, y: f32) -> Option<(f32, f32, f32)> {
        let f = self.surface(s)?;
        let (lx, ly) = f.local(x, y)?;
        f.page.body_point(lx, ly)
    }
    /// The middle of the bar, for what has no island to belong to.
    pub fn middle(&self) -> Rect {
        let r = self.resting().first().map_or(Rect::default(), |b| b.1);
        let room = self.row_room();
        if self.edge.vertical() { rect(r.x, room.cy(), r.w, 0.0) } else { rect(room.cx(), r.y, 0.0, r.h) }
    }
    /// The islands that are just that, not grown into a panel, and where they are or are heading.
    pub fn resting(&self) -> Vec<(Island, Rect)> {
        self.bar.iter().filter(|b| matches!(b.1.what, What::Island(_))).map(|b| (b.0, b.1.rect)).collect()
    }
    pub fn discord_visible(&self) -> bool {
        let above = self.pop.as_ref().is_some_and(|s| matches!(s.what, What::Windows(_))) || self.bar.iter().any(|b| matches!(b.1.what, What::Windows(_)));
        !self.vanished && self.side == Side::Here && (above || self.island(Island::Discord).is_some())
    }
    pub fn island(&self, i: Island) -> Option<Rect> {
        self.bar.iter().find(|b| b.0 == i).map(|b| b.1.rect)
    }

    /// The pointer is over the apps, at `x` in units of the interface, or no longer there.
    pub fn magnify(&self, x: Option<f32>, motion: Motion) {
        self.lensed.set(x.is_some());
        let _ = match x {
            Some(x) => self.follow_pointer(x),
            None => Ok(()),
        }
        .and_then(|_| self.lens.strength(x.is_some() as u8 as f32, motion.popover()));
    }
    pub fn lens_to(&self, x: f32, motion: Motion) {
        if !self.lensed.get() {
            return self.magnify(Some(x), motion);
        }
        let _ = self.follow_pointer(x);
    }
    fn follow_pointer(&self, along: f32) -> Result<()> {
        let start = self.island(Island::Apps).map_or(0.0, |r| self.edge.along(r.x, r.y));
        self.lens.follow((along - start) * self.scale)
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        for (_, s) in &self.bar {
            s.page.levels(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.bar.iter().any(|b| self.side.shows(b.0) && b.1.page.has_wave())
    }
    pub fn spin_record(&self, want: SpinWant, motion: Motion) {
        if let Some((_, s)) = self.bar.iter().find(|(i, _)| *i == Island::Pill) {
            s.page.spin_record(want, motion);
        }
    }
    pub fn sync_toast_ring(&self, want: RingWant) {
        if let Some((_, s)) = self.bar.iter().find(|(i, _)| *i == Island::Pill) {
            s.page.sync_countdown(want);
        }
    }
    pub fn sync_marks(&self, animated: bool, motion: Motion) {
        if let Some((_, s)) = self.bar.iter().find(|(i, _)| *i == Island::Apps) {
            s.page.sync_marks(animated, motion);
        }
    }

    /// Send islands over the edge (`false`) or bring them back (`true`), in a wave that starts at
    /// `from`, a place along the bar, or ends there. Returns how long the last one is on its way.
    fn carry(&self, st: &State, motion: Motion, from: Option<f32>, which: impl Fn(Island) -> Option<bool>) -> Duration {
        let _scr = st.on_screen(self.m.id);
        self.gfx.shared.with_corners(self.round, || {
            let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, base: self.scale, lens: &self.lens, changing_theme: self.changing_theme, pal: None };
            let edge = self.edge;
            let x = from.unwrap_or(edge.along(self.ctx.w, self.ctx.h) / 2.0);
            let far = |r: Rect| if self.alone { 0.0 } else { (edge.along(r.x, r.y) - x).max(x - edge.along(r.right(), r.bottom())).max(0.0) };
            let list: Vec<_> = self.bar.iter().filter_map(|(i, s)| Some((*i, s, &self.carriers.iter().find(|c| c.0 == *i)?.1, which(*i)?))).collect();
            let (first, last) = list.iter().map(|l| far(l.1.rect)).fold((f32::MAX, 0.0f32), |a, f| (a.0.min(f), a.1.max(f)));
            let mut longest = Duration::ZERO;
            for (i, s, c, on) in list {
                let f = far(s.rect);
                // Gathered under the pointer, from where they spread out.
                let r = s.rect;
                let pull = if self.alone { 0.0 } else { ((x - edge.along(r.cx(), r.cy())) * 0.24).clamp(-150.0, 150.0) * self.scale };
                let high = 76.0 * self.ctx.zoom.max(1.0);
                let depth = if edge.vertical() { (r.w + layout::margin(self.ctx)).max(high) } else { high };
                let away = |along, scale| {
                    let (x, y) = edge.xy(along, if edge.far() { depth } else { -depth } * self.scale);
                    Away { x, y, scale }
                };
                let _ = if on {
                    let after = motion.wave(f - first);
                    if i == Island::Apps {
                        let _ = s.page.emerge(&cx.inside(s.zoom), (x - edge.along(r.x, r.y)) / s.zoom, after);
                    }
                    // What grows from less swings further, so the place of the pointer stands out.
                    let near = (1.0 - f / 600.0).max(0.0);
                    c.enter(away(pull, 0.66 - 0.36 * near), motion.emerge(near), after, motion.content_out())
                } else {
                    // The furthest go first, the last one is where the pointer was.
                    let after = motion.wave((last - f) * 0.4);
                    longest = longest.max(after);
                    c.leave(away(pull * 0.6, 0.72), motion.sink(), after, motion.popover())
                };
            }
            longest + motion.popover()
        })
    }

    /// Step aside, or come back. `from`: where along the bar the pointer is, if it is on this screen.
    pub fn step_aside(&mut self, st: &State, motion: Motion, side: Side, from: Option<f32>) {
        let was = std::mem::replace(&mut self.side, side);
        if was == side {
            return;
        }
        if side.shows(Island::Pill) {
            let alone = side == Side::Pill;
            self.unseen |= !was.shows(Island::Pill) && self.alone != alone;
            self.alone = alone;
        }
        let time = self.carry(st, motion, from, |i| Some(side.shows(i)).filter(|on| *on != was.shows(i)));
        if side == Side::Gone {
            // Gone from the screen altogether, so the system can hand it to the video or the game.
            self.hide_at = Some(Instant::now() + time + Duration::from_millis(60));
            self.raise();
        } else if was == Side::Gone || side == Side::Here && st.cfg.games.fullscreen == FullscreenBar::HoldEdge {
            // Over a game it may have been left below, even with one island on show.
            self.wake();
        }
        self.mask(st);
    }
    fn wake(&mut self) {
        self.hide_at = None;
        win::visible(self.show, true);
        self.raise_layers();
    }
    /// Leave the edge to what is full screen: neither the pointer nor clicks end up with us there.
    pub fn keep_off(&mut self, st: &State, motion: Motion, on: bool) {
        if std::mem::replace(&mut self.kept_off, on) != on {
            if on { self.let_go(motion, false); }
            self.mask(st);
        }
    }
    /// The pointer touches the edge where the bar is hidden: answer at once.
    pub fn touched(&mut self, _st: &State, motion: Motion, x: f32) {
        let time = motion.bloom();
        if time.is_zero() || self.side == Side::Here {
            return;
        }
        if self.side == Side::Gone {
            self.wake();
            self.hide_at = Some(Instant::now() + time);
        }
        let edge = self.edge;
        let (x, y) = edge.xy(x * self.scale, if edge.far() { edge.along(self.m.h, self.m.w) as f32 } else { 0.0 });
        let _ = self.touch.at(x, y, time);
    }
    /// An island rises to meet the pointer.
    pub fn lift(&self, _st: &State, i: Island, up: bool, motion: Motion) {
        let Some(s) = self.surface(Slot::Bar(i)).filter(|s| i != Island::Apps && (!up || self.hosted() != Some(i) && matches!(s.what, What::Island(_)))) else { return };
        let edge = self.edge;
        let by = if edge.far() { -3.0 } else { 3.0 } * self.scale;
        let _ = s.glass.lift_axis(if up && !motion.reduced { by.round() } else { 0.0 }, motion.follow(), edge.vertical());
    }
    /// Would something of this size show here, with the pointer there on the desktop?
    pub fn touches(&self, (w, h): (f32, f32), at: (i32, i32)) -> bool {
        // As it leans, it takes a little more.
        let (x, y, r) = (at.0 - self.m.x, at.1 - self.m.y, (w.max(h) * self.scale) as i32 + 40);
        x > -r && x < self.m.w + r && y > -r && y < self.m.h + r
    }
    /// Something of the stash hangs on the pointer. Screens next to each other show their part of it.
    pub fn hold(&mut self, motion: Motion, b: &Bitmap, size: (f32, f32), at: (i32, i32), lean: f32) -> Result<()> {
        if self.kept_off || !self.touches(size, at) {
            self.let_go(motion, false);
            return Ok(());
        }
        let k = self.scale;
        if self.held.is_none() {
            let (w, h) = ((size.0 * k).round(), (size.1 * k).round());
            // By its lower part, so that the place it goes to can be seen.
            let v = Held::new(&self.gfx, b, (w, h), (w / 2.0, h * 0.86), k, motion.follow())?;
            self.panels.Children()?.InsertAtTop(&v.root)?;
            self.held = Some(v);
            // Over windows that stay on top as well.
            self.raise();
        }
        let v = self.held.as_ref().unwrap();
        v.at((at.0 - self.m.x) as f32, (at.1 - self.m.y) as f32)?;
        v.lean(lean, motion.swing())
    }
    /// The button is up. What was held goes into the program below, or is gone at once.
    pub fn let_go(&mut self, motion: Motion, gently: bool) {
        let Some(v) = self.held.take() else { return };
        let time = if gently { motion.popover() } else { Duration::ZERO };
        if !time.is_zero() {
            let _ = v.leave(motion.retreat(), time);
        }
        self.fading_drags.push((v.root, Instant::now() + time));
    }
    pub fn end_flight(&mut self) -> bool {
        let Some(v) = self.shot_flight.take() else { return false };
        let _ = self.panels.Children().and_then(|c| c.Remove(&v));
        true
    }
    /// The picture of a screenshot flies from the pointer into the pill. Says when it is there; `None`
    /// if it cannot go.
    pub fn fly(&mut self, st: &State, motion: Motion, f: &Flight) -> Option<Duration> {
        let sh = self.gfx.shared.clone();
        let _scr = st.on_screen(self.m.id);
        sh.with_corners(self.round, || {
            if st.pill() != Pill::Shot {
                return None;
            }
            let (b, at) = (&f.picture, f.at);
            let time = motion.flight();
            let k = self.scale;
            let pill = self.surface(Slot::Bar(Island::Pill)).filter(|s| !time.is_zero() && self.side.shows(Island::Pill) && matches!(s.what, What::Island(_)))?;
            let to = px(pill.outer(views::bar::shot_place(st)?), k);
            // As large as the pointer can hold, and all of it on the screen.
            let long = (f.width * k).min(self.m.w as f32 / 3.0);
            let (w, h) = if to.h > to.w { (long * to.w / to.h, long) } else { (long, long * to.h / to.w) };
            let on = |at: i32, size: f32, all: i32| (at as f32 - size / 2.0).clamp(12.0 * k, (all as f32 - size - 12.0 * k).max(12.0 * k));
            let from = rect(on(at.0 - self.m.x, w, self.m.w), on(at.1 - self.m.y, h, self.m.h), w, h);
            let v = smooth_compose::play::fly(&self.gfx, b, k, from, to, self.gfx.shared.corner(to.w, to.h, views::bar::SHOT_ROUND * pill.zoom * k), f.fresh, time).ok()?;
            self.panels.Children().and_then(|c| c.InsertAtTop(&v)).ok()?;
            self.shot_flight = Some(v);
            Some(time)
        })
    }
    /// Something has landed in an island: it gives way for a moment.
    pub fn land(&self, i: Island, motion: Motion) {
        if let Some(s) = self.surface(Slot::Bar(i)).filter(|_| !motion.reduced && self.side.shows(i)) {
            let _ = s.glass.press(true, None).and_then(|_| s.glass.press(false, motion.bounce()));
        }
    }
    /// For games: not even the thread at the edge stays.
    pub fn vanish(&mut self, gone: bool) {
        if std::mem::replace(&mut self.vanished, gone) != gone {
            win::visible(self.input, !gone);
        }
    }

    /// Finish what was scheduled. Returns when to look again.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut soon = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        for s in self.bar.iter_mut().map(|b| &mut b.1).chain([&mut self.pop, &mut self.sheet, &mut self.desk, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten()) {
            soon(s.tick(now));
        }
        self.leaving.retain_mut(|l| {
            let t = l.surface.tick(now);
            soon(t);
            // A surface on its way out lives until its glass is hidden.
            let keep = l.surface.glass.leaving();
            if !keep {
                let _ = match &l.carrier {
                    Some(c) => self.bars.Children().and_then(|k| k.Remove(&c.visual)),
                    None => l.surface.glass.root.Parent().and_then(|p| p.Children()).and_then(|k| k.Remove(&l.surface.glass.root)),
                };
            }
            keep
        });
        if self.desk.is_none() && !self.settings_region.is_empty()
            && !self.leaving.iter().any(|l| matches!(l.surface.what, What::Settings(_))) {
            win::visible(self.settings_hwnd, false);
            self.settings_region.clear();
            self.desk_bounds = None;
            win::region(self.settings_hwnd, &[]);
        }
        let _ = self.frame();
        for layer in [WindowLayer::Bar, WindowLayer::Popup] {
            let due = match layer {
                WindowLayer::Bar => self.bar_thumbs_at,
                WindowLayer::Popup => self.popup_thumbs_at,
                WindowLayer::Over => None,
            }
            .is_some_and(|t| now >= t);
            if due {
                let list = self.wanted_pictures_on(layer);
                let r = self.picture_corner();
                if let Some((thumbs, at)) = self.thumbs_mut(layer) {
                    *at = None;
                    thumbs.show(&list, r);
                }
            }
            if let Some((thumbs, at)) = self.thumbs_mut(layer) {
                soon(*at);
                soon(thumbs.tick(now));
            }
        }
        let panels = &self.panels;
        self.fading_drags.retain(|(v, t)| {
            if now >= *t {
                let _ = panels.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        soon(self.fading_drags.iter().map(|f| f.1).min());
        if self.hide_at.is_some_and(|t| now >= t) {
            self.hide_at = None;
        }
        if let Some((end, left)) = self.nav_clip {
            if now < end {
                soon(Some(end));
            } else {
                self.nav_clip = None;
                if let Some(nav) = self.settings_region.first_mut().filter(|nav| nav.0 != left) {
                    nav.0 = left;
                    win::region(self.settings_hwnd, &self.settings_region);
                }
            }
        }
        soon(self.hide_at);
        self.sync_windows();
        next
    }
    pub fn raise(&self) {
        let layers = raise_layers_order(
            &self.layer_struct(),
            self.side,
            self.kept_off,
            [win::is_visible(self.show), win::is_visible(self.popup), win::is_visible(self.over)],
        );
        if !layers.is_empty() {
            win::raise(&self.m, &layers);
        }
    }
    fn raise_layers(&self) {
        win::raise(&self.m, &self.layer_windows());
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.bar_thumbs.clear();
        self.popup_thumbs.clear();
        self.strip = None;
        win::destroy(self.settings_hwnd);
        crate::uia::forget(self.input);
        crate::drop::refuse(self.input);
        win::destroy(self.input);
        win::destroy(self.over);
        win::destroy(self.popup);
        win::destroy(self.show);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_grows_out_of_a_button_stays_off_the_glass_beside_it() {
        // Names under, over and beside a button of the bar.
        for (r, button) in [
            (rect(100.0, 58.0, 260.0, 25.0), (230.0, 28.0)),
            (rect(100.0, 990.0, 260.0, 25.0), (230.0, 1050.0)),
            (rect(58.0, 300.0, 260.0, 25.0), (28.0, 312.0)),
            (rect(1600.0, 300.0, 260.0, 25.0), (1892.0, 312.0)),
        ] {
            let (x, y) = within(r, button.0, button.1);
            // On the way, at any size, it lies in the place where it comes to rest.
            for k in [0.0, 0.3, 0.7, 1.0] {
                let now = rect(x + (r.x - x) * k, y + (r.y - y) * k, r.w * k, r.h * k);
                assert!(now.x >= r.x - 0.01 && now.y >= r.y - 0.01 && now.right() <= r.right() + 0.01 && now.bottom() <= r.bottom() + 0.01);
            }
        }
        // A menu that opens under the pointer still comes out of it.
        assert_eq!(within(rect(10.0, 10.0, 100.0, 100.0), 10.0, 10.0), (10.0, 10.0));
    }
    #[test]
    fn late_hide_reclaims_each_display_without_a_new_strip_position() {
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            for first in [0, 1] {
                let mut hidden = [false; 2];
                for step in 0..=2 {
                    if step == 1 { hidden[first] = true; }
                    if step == 2 { hidden[1 - first] = true; }
                    for (n, &(x, y, d)) in [(0, 0, 48), (-2560, -180, 72)].iter().enumerate() {
                        let screen = RECT { left: x, top: y, right: x + 1920, bottom: y + 1080 };
                        let strip = match edge {
                            Edge::Top => RECT { top: y + d, bottom: y + d + 55, ..screen },
                            Edge::Bottom => RECT { top: screen.bottom - d - 55, bottom: screen.bottom - d, ..screen },
                            Edge::Left => RECT { left: x + d, right: x + d + 55, ..screen },
                            Edge::Right => RECT { left: screen.right - d - 55, right: screen.right - d, ..screen },
                        };
                        assert_eq!(row_bounds(edge, screen, strip, |_| hidden[n]) == screen, hidden[n]);
                    }
                }
            }
        }
    }

    #[test]
    fn hidden_explorer_does_not_push_the_row_down_on_either_display() {
        for left in [0, 1920] {
            let screen = RECT { left, top: 0, right: left + 1920, bottom: 1080 };
            let explorer = RECT { bottom: 48, ..screen };
            let strip = RECT { top: 48, bottom: 103, ..screen };
            assert_eq!(row_bounds(Edge::Top, screen, strip, |gap| gap == explorer), screen);
            assert_eq!(row_bounds(Edge::Top, screen, strip, |_| false).top, 48);
            let other = RECT { left: 1920 - left, right: 3840 - left, ..explorer };
            assert_eq!(row_bounds(Edge::Top, screen, strip, |gap| gap == other).top, 48);
            let stacked = RECT { top: 112, bottom: 167, ..screen };
            assert_eq!(row_bounds(Edge::Top, screen, stacked, |gap| gap == explorer).top, 112);
            let shortened = RECT { left: left + 60, ..strip };
            assert_eq!(row_bounds(Edge::Top, screen, shortened, |gap| gap == explorer), RECT { left: left + 60, ..screen });
        }
    }

    #[test]
    fn hidden_explorer_uses_physical_coordinates_on_all_edges() {
        let screen = RECT { left: -2560, top: -180, right: 0, bottom: 1260 };
        for d in [48, 60, 72, 84, 96] {
            for (edge, bar, strip) in [
                (Edge::Top, RECT { bottom: screen.top + d, ..screen }, RECT { top: screen.top + d, bottom: screen.top + 2*d, ..screen }),
                (Edge::Bottom, RECT { top: screen.bottom - d, ..screen }, RECT { top: screen.bottom - 2*d, bottom: screen.bottom - d, ..screen }),
                (Edge::Left, RECT { right: screen.left + d, ..screen }, RECT { left: screen.left + d, right: screen.left + 2*d, ..screen }),
                (Edge::Right, RECT { left: -d, ..screen }, RECT { left: -2*d, right: -d, ..screen }),
            ] {
                assert_eq!(row_bounds(edge, screen, strip, |gap| gap == bar), screen);
                assert_ne!(row_bounds(edge, screen, strip, |_| false), screen);
                assert_eq!(row_bounds(edge, screen, screen, |_| panic!("no gap")), screen);
            }
        }
    }

    #[test]
    fn settings_clip_leaves_antialiasing_and_roundtrips_input() {
        for z in [0.75, 1.0, 1.25, 1.5, 2.0] {
            let map = DeskMap { dx: -74.0, dy: -45.0, z };
            let (l, t, r, b, _) = map.clip((120, 80, 460, 900, 12));
            assert!(l < map.x(120.0) && t < map.y(80.0) && r > map.x(460.0) && b > map.y(900.0));
            assert_eq!(map.local(map.x(320.0), map.y(160.0)), (320, 160));
        }
    }
    #[test]
    fn floating_panels_leave_their_islands_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        for floating in [false, true, false] {
            st.cfg.bar.floating_panels = floating;
            assert_eq!(grows_from(&st, &What::Start), None);
            assert_eq!(hosted_by(&st, &What::Start), (!floating).then_some(Island::Apps));
            // They open around their islands, like Start does, and take no island away.
            let around = |what: &What| {
                assert_eq!(grows_from(&st, what), None, "{what:?}");
                hosted_by(&st, what)
            };
            for what in [What::Home, What::Clips, What::Code, What::Shot, What::Update] {
                assert_eq!(around(&what), (!floating).then_some(Island::Pill));
            }
            for what in [What::Quick(Quick::Main), What::Quick(Quick::Tray), What::Weather, What::Downloads] {
                assert_eq!(around(&what), (!floating).then_some(Island::Status));
            }
            for i in st.cfg.bar.shown().into_iter().filter(|i| !i.fixed()) {
                assert_eq!(around(&What::Widget(i)), (!floating).then_some(i));
            }
            assert_eq!(grows_from(&st, &What::Widget(Island::Apps)), None);
        }
    }
    #[test]
    fn a_panel_without_its_island_takes_the_next_best() {
        use Island::*;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, russian: false, accent: None };
        let mut st = State::new(Default::default(), look);
        let all = [What::Start, What::Home, What::Clips, What::Quick(Quick::Main), What::Weather, What::Widget(Memory), What::Widget(Github)];
        let now = |st: &State| {
            all.clone().map(|w| {
                let owner = panel_owner(st, &w).unwrap();
                // Around it, never instead of it.
                assert_eq!((grows_from(st, &w), hosted_by(st, &w)), (None, Some(owner)));
                owner
            })
        };
        assert_eq!(now(&st), [Apps, Pill, Pill, Status, Status, Memory, Pill]);
        st.cfg.bar.show(Pill, false);
        assert_eq!(now(&st), [Apps, Status, Status, Status, Status, Memory, Apps]);
        st.cfg.bar.show(Status, false);
        st.cfg.bar.show(Memory, false);
        assert_eq!(now(&st), [Apps; 7]);
        // The pill is out for a moment: what it tells opens there, Start is where it always is.
        st.volume_until = Some(Instant::now() + Duration::from_secs(60));
        assert_eq!(now(&st), [Apps, Pill, Apps, Apps, Apps, Apps, Apps]);
        assert_eq!(hosted_by(&st, &What::Shot), Some(Pill));
        st.cfg.bar.show(Pill, true);
        assert_eq!(now(&st), [Apps, Pill, Pill, Pill, Pill, Pill, Pill]);
    }
    #[test]
    fn the_bar_leaves_only_when_nobody_needs_it() {
        let away = Scene { away: true, ..Default::default() };
        assert_eq!(Side::of(Scene { news: true, middle: true, ..Default::default() }), Side::Here);
        assert_eq!(Side::of(away), Side::Gone);
        assert_eq!(Side::of(Scene { revealed: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { used: true, news: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { news: true, middle: true, ..away }), Side::Pill);
        assert_eq!(Side::of(Scene { middle: true, ..away }), Side::Panel);
        assert!(Side::Pill.shows(Island::Pill) && !Side::Pill.shows(Island::Apps));
    }

    #[test]
    fn popup_goes_to_its_own_layer_only_for_previews_and_tips() {
        assert_eq!(popup_layer(&What::Windows("app".into())), WindowLayer::Popup);
        assert_eq!(popup_layer(&What::Tip("hint".into())), WindowLayer::Over);
        assert_eq!(popup_layer(&What::SettingsTip("hint".into(), 1)), WindowLayer::Over);
        assert_eq!(popup_layer(&What::AppVolume), WindowLayer::Over);
        assert_eq!(popup_layer(&What::Menu(Menu::NotesBar)), WindowLayer::Over);
        for bar_what in [
            What::Start,
            What::Home,
            What::Clips,
            What::Shot,
            What::Code,
            What::Notes,
            What::Update,
            What::Weather,
            What::Downloads,
            What::Quick(Quick::Main),
            What::Widget(Island::Apps),
            What::Switcher,
            What::Carried(1),
            What::Lifted,
            What::Welcome(0),
        ] {
            assert_eq!(popup_layer(&bar_what), WindowLayer::Bar, "{bar_what:?}");
        }
        assert_eq!(surface_target(&What::Windows("app".into()), false), SurfaceTarget::Layer(WindowLayer::Popup));
        assert_eq!(surface_target(&What::Settings(Page::General), false), SurfaceTarget::Desk);
        assert_eq!(surface_target(&What::Home, true), SurfaceTarget::Layer(WindowLayer::Bar));
        assert_eq!(surface_target(&What::Tip("hint".into()), false), SurfaceTarget::Layer(WindowLayer::Over));
    }

    #[test]
    fn display_layers_are_ordered_below_input() {
        assert_eq!(DISPLAY_LAYERS, [WindowLayer::Bar, WindowLayer::Popup, WindowLayer::Over]);
        assert!(WindowLayer::Bar < WindowLayer::Popup && WindowLayer::Popup < WindowLayer::Over);
        let layers = win::Layers { show: 1, popup: 2, over: 3, input: 4 };
        for side in [Side::Here, Side::Pill, Side::Panel] {
            assert_eq!(raise_layers_order(&layers, side, false, [false, false, false]), vec![1, 2, 3, 4]);
            assert_eq!(raise_layers_order(&layers, side, true, [true, true, false]), vec![1, 2, 3, 4]);
        }
        assert!(raise_layers_order(&layers, Side::Gone, true, [true, true, true]).is_empty());
        assert_eq!(raise_layers_order(&layers, Side::Gone, false, [false, false, false]), vec![4]);
        assert_eq!(raise_layers_order(&layers, Side::Gone, false, [true, true, false]), vec![1, 2, 4]);
        assert_eq!(raise_layers_order(&layers, Side::Gone, false, [false, true, true]), vec![2, 3, 4]);
    }

    #[test]
    fn popup_and_over_windows_stay_hidden_while_empty() {
        let empty = LayerState::default();
        for layer in [WindowLayer::Popup, WindowLayer::Over] {
            for side in [Side::Here, Side::Pill, Side::Panel, Side::Gone] {
                assert!(!layer_window_visible(layer, side, false, empty));
                assert!(!layer_window_visible(layer, side, true, empty));
            }
            assert!(layer_window_visible(layer, Side::Here, false, LayerState { active: true, ..empty }));
            assert!(layer_window_visible(layer, Side::Gone, false, LayerState { leaving: true, ..empty }));
            assert!(layer_window_visible(layer, Side::Here, false, LayerState { thumbs: true, ..empty }));
        }
        for side in [Side::Here, Side::Pill, Side::Panel] {
            assert!(layer_window_visible(WindowLayer::Bar, side, false, empty));
        }
        assert!(layer_window_visible(WindowLayer::Bar, Side::Gone, true, empty));
        assert!(layer_window_visible(WindowLayer::Bar, Side::Gone, false, LayerState { leaving: true, ..empty }));
        assert!(!layer_window_visible(WindowLayer::Bar, Side::Gone, false, empty));
    }

    #[test]
    fn settings_tips_stay_visible_when_bar_is_gone() {
        let bar_tip = What::Tip("hint".into());
        let volume = What::AppVolume;
        let settings_tip = What::SettingsTip("hint".into(), 1);
        for side in [Side::Here, Side::Pill, Side::Panel] {
            for desk_off in [false, true] {
                assert!(tip_visible(&bar_tip, side, desk_off));
                assert!(tip_visible(&volume, side, desk_off));
            }
        }
        assert!(!tip_visible(&bar_tip, Side::Gone, false));
        assert!(!tip_visible(&volume, Side::Gone, false));
        for side in [Side::Here, Side::Pill, Side::Panel, Side::Gone] {
            assert!(tip_visible(&settings_tip, side, false));
            assert!(!tip_visible(&settings_tip, side, true));
        }
    }
}
