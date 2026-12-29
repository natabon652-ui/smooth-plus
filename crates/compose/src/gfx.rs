//! Devices shared by the whole process, and surfaces to paint on.
use crate::effect::Effect;
use crate::glass::span;
use crate::painter::{Painter, Shared};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Win32::Foundation::{HMODULE, POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::WinRT::Composition::*;
use windows::UI::Composition::*;
use windows_numerics::{Matrix3x2, Vector2};

pub struct Gfx {
    pub compositor: Compositor,
    pub factory: ID2D1Factory1,
    device: RefCell<ID2D1Device>,
    d3d: RefCell<ID3D11Device>,
    surfaces: CompositionGraphicsDevice,
    pub shared: Rc<Shared>,
    /// Bumped when the graphics device is replaced; every surface must be painted again.
    generation: Cell<u64>,
    /// Makes the brushes that turn one picture into another.
    mixes: OnceCell<CompositionEffectFactory>,
    /// What drifts in the glass goes by this, so that it is one movement in all of it: `t` goes from 0 to 1, over and over.
    clock: OnceCell<CompositionPropertySet>,
    lap: Cell<Option<Duration>>,
}

/// Where the lights in the glass stand when nothing may move.
pub(crate) const STILL: f32 = 0.12;

/// Painting happens on the processor: a page is a few milliseconds of work, once, and every
/// movement after that belongs to the system compositor. A device on the graphics card paints no
/// faster and costs some 80 MB of driver memory, a dozen threads, and on laptops an awake card.
fn d3d_device() -> Result<ID3D11Device> {
    unsafe {
        let mut dev = None;
        let mut last = Error::empty();
        for kind in [D3D_DRIVER_TYPE_WARP, D3D_DRIVER_TYPE_HARDWARE] {
            match D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, None) {
                Ok(()) => break,
                Err(e) => last = e,
            }
        }
        dev.ok_or(last)
    }
}

impl Gfx {
    /// The calling thread needs a dispatcher queue.
    pub fn new() -> Result<Rc<Gfx>> {
        unsafe {
            let compositor = Compositor::new()?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d3d = d3d_device()?;
            let device = factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
            let surfaces = compositor.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&device)?;
            Ok(Rc::new(Gfx { compositor, shared: Rc::new(Shared::new(&factory)?), factory, device: RefCell::new(device), d3d: RefCell::new(d3d), surfaces, generation: Cell::new(1), mixes: OnceCell::new(), clock: OnceCell::new(), lap: Cell::new(None) }))
        }
    }
    /// Only what is needed to measure text.
    pub fn fonts() -> Result<Shared> {
        unsafe { Shared::new(&D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?) }
    }
    pub fn generation(&self) -> u64 {
        self.generation.get()
    }
    /// Call when the display changes or painting fails. Returns true when everything must be repainted.
    pub fn recover(&self) -> bool {
        unsafe {
            if self.d3d.borrow().GetDeviceRemovedReason().is_ok() {
                return false;
            }
            let made = (|| -> Result<()> {
                let d3d = d3d_device()?;
                let device = self.factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
                self.surfaces.cast::<ICompositionGraphicsDeviceInterop>()?.SetRenderingDevice(&device)?;
                *self.d3d.borrow_mut() = d3d;
                *self.device.borrow_mut() = device;
                Ok(())
            })();
            if made.is_ok() {
                self.generation.set(self.generation.get() + 1);
            }
            made.is_ok()
        }
    }
    /// Give back memory kept for speed; called when nothing is open.
    pub fn trim(&self) {
        unsafe {
            self.device.borrow().ClearResources(0);
            if let Ok(d) = self.d3d.borrow().cast::<IDXGIDevice3>() {
                d.Trim();
            }
        }
    }
    pub fn layer(self: &Rc<Self>) -> Result<Layer> {
        Ok(Layer {
            visual: self.compositor.CreateSpriteVisual()?,
            brush: self.compositor.CreateSurfaceBrush()?,
            gfx: self.clone(),
            surface: RefCell::new(None),
            size: Cell::new((0, 0)),
            painted: Cell::new(0),
            turning: Cell::new(None),
        })
    }
    pub(crate) fn clock(&self) -> Result<&CompositionPropertySet> {
        if self.clock.get().is_none() {
            let p = self.compositor.CreatePropertySet()?;
            p.InsertScalar(h!("t"), STILL)?;
            let _ = self.clock.set(p);
        }
        Ok(self.clock.get().unwrap())
    }
    /// Let the lights in the glass drift, `lap` for once around, or stand still where they are. The compositor has to
    /// draw every frame while they do, so they should only when somebody can see it.
    pub fn drift(&self, lap: Option<Duration>) -> Result<()> {
        let was = self.lap.replace(lap);
        if was == lap {
            return Ok(());
        }
        let clock = self.clock()?;
        match (was, lap) {
            (_, None) => clock.TryGetAnimationController(h!("t"))?.Pause(),
            (None, Some(_)) if clock.TryGetAnimationController(h!("t")).and_then(|c| c.Resume()).is_ok() => Ok(()),
            (_, Some(lap)) => {
                let a = self.compositor.CreateScalarKeyFrameAnimation()?;
                let even = self.compositor.CreateLinearEasingFunction()?;
                a.InsertKeyFrame(0.0, 0.0)?;
                a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &even)?;
                a.SetDuration(span(lap))?;
                a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                clock.StartAnimation(h!("t"), &a)
            }
        }
    }
    fn mix(&self) -> Result<CompositionEffectBrush> {
        if self.mixes.get().is_none() {
            let source = |n: &HSTRING| CompositionEffectSourceParameter::Create(n)?.cast();
            let names: windows_collections::IIterable<HSTRING> = vec![h!("mix.First").clone(), h!("mix.Second").clone()].into();
            let _ = self.mixes.set(self.compositor.CreateEffectFactoryWithProperties(&Effect::mix(source(h!("a"))?, source(h!("b"))?), &names)?);
        }
        self.mixes.get().unwrap().CreateBrush()
    }
    /// Paint into memory instead of on screen. Pixels are premultiplied BGRA.
    pub fn offscreen(&self, w: u32, h: u32, scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<Vec<u8>> {
        unsafe {
            let dc = self.device.borrow().CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
            let mut props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: format, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
            let size = D2D_SIZE_U { width: w, height: h };
            let target = dc.CreateBitmap(size, None, 0, &props)?;
            props.bitmapOptions = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let read = dc.CreateBitmap(size, None, 0, &props)?;
            dc.SetTarget(&target);
            dc.BeginDraw();
            dc.Clear(None);
            let base = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: 0.0, M32: 0.0 };
            draw(&mut Painter::new(&dc, self, base, scale, (w as f32 / scale, h as f32 / scale)));
            dc.EndDraw(None, None)?;
            read.CopyFromBitmap(None, &target, None)?;
            let m = read.Map(D2D1_MAP_OPTIONS_READ)?;
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h as usize {
                out.extend_from_slice(std::slice::from_raw_parts(m.bits.add(y * m.pitch as usize), w as usize * 4));
            }
            read.Unmap()?;
            Ok(out)
        }
    }
}

/// A piece of painted content: one visual, one surface.
pub struct Layer {
    pub visual: SpriteVisual,
    brush: CompositionSurfaceBrush,
    gfx: Rc<Gfx>,
    surface: RefCell<Option<CompositionDrawingSurface>>,
    size: Cell<(i32, i32)>,
    painted: Cell<u64>,
    /// Until when what was there before is still seen.
    turning: Cell<Option<Instant>>,
}

impl Layer {
    /// Paint `w`×`h` DIPs at `scale`. The surface is reused while the size stays the same.
    pub fn paint(&self, w: f32, h: f32, scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        let px = ((w * scale).ceil().max(1.0) as i32, (h * scale).ceil().max(1.0) as i32);
        unsafe {
            let mut slot = self.surface.borrow_mut();
            if slot.is_none() {
                let s = self.gfx.surfaces.CreateDrawingSurface(Size { Width: px.0 as f32, Height: px.1 as f32 }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
                self.brush.SetSurface(&s)?;
                Self::lay(&self.brush)?;
                if self.visual.Brush().is_err() {
                    self.visual.SetBrush(&self.brush)?;
                }
                *slot = Some(s);
                self.size.set(px);
            }
            let interop: ICompositionDrawingSurfaceInterop = slot.as_ref().unwrap().cast()?;
            if self.size.get() != px {
                interop.Resize(windows::Win32::Foundation::SIZE { cx: px.0, cy: px.1 })?;
                self.size.set(px);
            }
            self.visual.SetSize(Vector2 { X: px.0 as f32, Y: px.1 as f32 })?;
            let mut at = POINT::default();
            let dc: ID2D1DeviceContext = interop.BeginDraw(None, &mut at)?;
            dc.SetDpi(96.0, 96.0);
            let base = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: at.x as f32, M32: at.y as f32 };
            dc.SetTransform(&base);
            dc.Clear(None);
            draw(&mut Painter::new(&dc, &self.gfx, base, scale, (w, h)));
            interop.EndDraw()?;
            self.painted.set(self.gfx.generation());
            Ok(())
        }
    }
    /// Point for point, from the corner at the top left.
    fn lay(b: &CompositionSurfaceBrush) -> Result<()> {
        b.SetStretch(CompositionStretch::None)?;
        b.SetHorizontalAlignmentRatio(0.0)?;
        b.SetVerticalAlignmentRatio(0.0)
    }
    /// Change what the visual shows, and keep the mask it may have.
    fn show(&self, b: &CompositionBrush) -> Result<()> {
        match self.visual.Brush().and_then(|m| m.cast::<CompositionMaskBrush>()) {
            Ok(m) => m.SetSource(b),
            Err(_) => self.visual.SetBrush(b),
        }
    }
    /// Paint again, and let what was there turn into it. The two are added up, not laid over each other, so what is
    /// the same in both stays as it is all the time.
    pub fn turn(&self, w: f32, h: f32, scale: f32, time: Duration, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        let now = Instant::now();
        let busy = self.turning.get().is_some_and(|t| now < t);
        // While it turns, the picture that is coming can still change.
        let old = if time.is_zero() || busy || self.stale() { None } else { self.surface.borrow_mut().take() };
        let Some(old) = old else { return self.paint(w, h, scale, draw) };
        let c = &self.gfx.compositor;
        let was = c.CreateSurfaceBrushWithSurface(&old)?;
        was.SetStretch(self.brush.Stretch()?)?;
        was.SetHorizontalAlignmentRatio(0.0)?;
        was.SetVerticalAlignmentRatio(0.0)?;
        self.paint(w, h, scale, draw)?;
        let mix = self.gfx.mix()?;
        mix.SetSourceParameter(h!("a"), &was)?;
        mix.SetSourceParameter(h!("b"), &self.brush)?;
        let props = mix.Properties()?;
        for (name, from) in [(h!("mix.First"), 1.0), (h!("mix.Second"), 0.0)] {
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(0.0, from)?;
            a.InsertKeyFrame(1.0, 1.0 - from)?;
            a.SetDuration(span(time))?;
            props.StartAnimation(name, &a)?;
        }
        self.show(&mix.cast()?)?;
        self.turning.set(Some(now + time + Duration::from_millis(30)));
        Ok(())
    }
    /// Take over what `from` shows lower than `y` pixels, and show it from `to` on, so that it can turn into something else.
    pub fn below(&self, from: &Layer, y: i32, to: i32, w: f32, h: f32, scale: f32) -> Result<()> {
        let (sw, sh) = from.size.get();
        if !(0..sh).contains(&y) || from.stale() {
            return Ok(());
        }
        let part: IDXGISurface = unsafe {
            let slot = from.surface.borrow();
            let Some(s) = slot.as_ref() else { return Ok(()) };
            let how = D3D11_TEXTURE2D_DESC {
                Width: sw as u32,
                Height: (sh - y) as u32,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let mut copy = None;
            self.gfx.d3d.borrow().CreateTexture2D(&how, None, Some(&mut copy))?;
            let copy = copy.ok_or(windows::Win32::Foundation::E_FAIL)?;
            s.cast::<ICompositionDrawingSurfaceInterop2>()?.CopySurface(&copy, 0, 0, Some(&RECT { left: 0, top: y, right: sw, bottom: sh }))?;
            copy.cast()?
        };
        self.turning.set(None);
        self.paint(w, h, scale, |p| p.pixels(&part, to as f32))
    }
    /// Wipe out all that is lower than `y` pixels.
    pub fn wipe(&self, y: i32) -> Result<()> {
        let (w, h) = self.size.get();
        let slot = self.surface.borrow();
        let Some(s) = slot.as_ref().filter(|_| (0..h).contains(&y) && !self.stale()) else { return Ok(()) };
        unsafe {
            let interop: ICompositionDrawingSurfaceInterop = s.cast()?;
            let mut at = POINT::default();
            let dc: ID2D1DeviceContext = interop.BeginDraw(Some(&RECT { left: 0, top: y, right: w, bottom: h }), &mut at)?;
            dc.SetDpi(96.0, 96.0);
            dc.SetTransform(&Matrix3x2::identity());
            let (x, y, w, h) = (at.x as f32, at.y as f32, w as f32, (h - y) as f32);
            dc.PushAxisAlignedClip(&D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }, D2D1_ANTIALIAS_MODE_ALIASED);
            dc.Clear(None);
            dc.PopAxisAlignedClip();
            interop.EndDraw()
        }
    }
    /// Show the picture of another layer from now on.
    pub fn adopt(&self, other: &Layer) -> Result<()> {
        let Some(s) = other.surface.borrow_mut().take() else { return Ok(()) };
        self.brush.SetSurface(&s)?;
        *self.surface.borrow_mut() = Some(s);
        let (w, h) = other.size.get();
        self.size.set((w, h));
        self.painted.set(other.painted.get());
        self.visual.SetSize(Vector2 { X: w as f32, Y: h as f32 })?;
        self.turning.set(None);
        self.show(&self.brush.cast()?)
    }
    /// Let go of what was there before once it has gone. When to look again, if it has not yet.
    pub fn settle(&self, now: Instant) -> Option<Instant> {
        let until = self.turning.get()?;
        if now < until {
            return Some(until);
        }
        self.turning.set(None);
        let _ = self.brush.cast().and_then(|b| self.show(&b));
        None
    }
    /// Pixels that scale with the visual, for things that get magnified.
    pub fn stretch(&self) -> Result<()> {
        self.brush.SetStretch(CompositionStretch::Fill)
    }
    /// The device was replaced since this was painted.
    pub fn stale(&self) -> bool {
        self.painted.get() != self.gfx.generation()
    }
    pub fn brush(&self) -> &CompositionSurfaceBrush {
        &self.brush
    }
}
