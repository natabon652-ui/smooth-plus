//! Dragging something from the stash into another program. Windows runs such a drag in a loop of its
//! own until the button is let go. That happens on another thread, so that ours goes on living and
//! can move the picture: Windows itself draws one only over programs that ask for it.
use crate::jobs::{Link, Msg};
use smooth_platform::util::{cursor, thread};
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    Arc,
};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::Com::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{MK_LBUTTON, MK_MBUTTON, MK_RBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, PostThreadMessageW, SM_SWAPBUTTON, WM_KEYDOWN};

/// What is being dragged.
pub enum Load {
    Files(Vec<String>),
    Text(String),
}

/// One of ours is under way, so our own windows do not want it.
pub static OURS: AtomicBool = AtomicBool::new(false);

// DoDragDrop may still be waiting for a target after the button was released.
pub fn held() -> bool {
    unsafe {
        let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(button.0 as i32) < 0
    }
}

#[derive(Default)]
pub struct Signal {
    thread: AtomicU32,
    cancelled: AtomicBool,
}

impl Signal {
    pub fn active(&self) -> bool {
        OURS.load(Relaxed) && !self.cancelled.load(Relaxed) && held()
    }

    pub fn cancel(&self) {
        if self.cancelled.swap(true, Relaxed) { return; }
        let tid = self.thread.load(Relaxed);
        if tid != 0 {
            // Wake only our OLE loop. A WM_NULL need not cause QueryContinueDrag.
            unsafe { let _ = PostThreadMessageW(tid, WM_KEYDOWN, WPARAM(VK_ESCAPE.0 as usize), LPARAM(1)); }
        }
    }
}

fn should_continue(esc: bool, async_esc: bool, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
    // With the buttons swapped, these are swapped too.
    if esc || async_esc || keys.contains(MK_RBUTTON) || keys.contains(MK_MBUTTON) {
        DRAGDROP_S_CANCEL
    } else if !keys.contains(MK_LBUTTON) {
        DRAGDROP_S_DROP
    } else {
        S_OK
    }
}

#[implement(IDropSource)]
struct Source(Arc<Signal>);
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, esc: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        // Raised windows take keyboard focus away from our drag thread, so poll Escape directly too.
        let cancelled = self.0.cancelled.load(Relaxed) || smooth_platform::util::pressed(VK_ESCAPE);
        should_continue(esc.as_bool(), cancelled, keys)
    }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Begin, while the button is down. The answer is `Msg::Taken`; `false` if there will be none.
pub fn start(link: &Link, load: Load, signal: Arc<Signal>) -> bool {
    let link = link.clone();
    let ui = unsafe { GetCurrentThreadId() };
    OURS.store(true, Relaxed);
    // Discard any Escape tap from before this drag.
    smooth_platform::util::pressed(VK_ESCAPE);
    let run = move || unsafe {
        let ole = OleInitialize(None);
        let me = GetCurrentThreadId();
        // The button went down in one of our windows. Sharing the state of the input with that
        // thread lets this one take over the pointer.
        let shared = AttachThreadInput(me, ui, true).as_bool();
        let done = drag(&load, &link, &signal);
        signal.thread.store(0, Relaxed);
        if shared {
            let _ = AttachThreadInput(me, ui, false);
        }
        OURS.store(false, Relaxed);
        link.send(Msg::Taken(done.unwrap_or(false)));
        if ole.is_ok() {
            OleUninitialize();
        }
    };
    let ok = std::thread::Builder::new().name("drag".into()).spawn(run).is_ok();
    if !ok {
        OURS.store(false, Relaxed);
    }
    ok
}

/// Tell about the pointer once in every picture on the screen, for as long as something is dragged.
/// The loop of Windows speaks up only over programs that take such things.
fn watch(link: &Link, signal: &Signal) {
    let mut was = None;
    loop {
        if unsafe { DwmFlush() }.is_err() {
            std::thread::sleep(Duration::from_millis(8));
        }
        // A second drag can start before this frame ends. Never follow it.
        if signal.thread.load(Relaxed) == 0 { break; }
        if smooth_platform::util::pressed(VK_ESCAPE) {
            signal.cancel();
            break;
        }
        if !signal.active() {
            // A slow drop target can keep DoDragDrop busy after button-up.
            link.send(Msg::Dragged);
            break;
        }
        let at = Some(cursor());
        if at != was {
            was = at;
            link.send(Msg::Dragged);
        }
    }
}

unsafe fn drag(load: &Load, link: &Link, signal: &Arc<Signal>) -> Result<bool> {
    unsafe {
        let data = match load {
            Load::Files(f) => files(f)?,
            Load::Text(t) => text(t)?,
        };
        if !signal.active() {
            return Ok(false);
        }
        let source: IDropSource = Source(signal.clone()).into();
        signal.thread.store(GetCurrentThreadId(), Relaxed);
        let (eyes, watch_signal) = (link.clone(), signal.clone());
        thread("pointer", move || watch(&eyes, &watch_signal));
        if !signal.active() { return Ok(false); }
        let mut effect = DROPEFFECT_NONE;
        // Only ever a copy: the picture belongs to the stash, and what was copied stays where it is.
        let r = DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect);
        Ok(r == DRAGDROP_S_DROP && effect != DROPEFFECT_NONE)
    }
}

/// The same object Explorer would drag, so that every program knows what to do with it.
unsafe fn files(f: &[String]) -> Result<IDataObject> {
    unsafe {
        // The shell takes no path with slashes the other way round.
        let id = |p: &String| ILCreateFromPathW(&HSTRING::from(p.replace('/', "\\"))) as *const Common::ITEMIDLIST;
        let ids: Vec<_> = f.iter().map(id).filter(|p| !p.is_null()).collect();
        if ids.is_empty() {
            return Err(E_FAIL.into());
        }
        let all = SHCreateShellItemArrayFromIDLists(&ids);
        ids.iter().for_each(|p| ILFree(Some(*p)));
        all?.BindToHandler(None, &BHID_DataObject)
    }
}
unsafe fn text(t: &str) -> Result<IDataObject> {
    unsafe {
        let data: IDataObject = SHCreateDataObject(None, None, None)?;
        let b: Vec<u16> = t.encode_utf16().chain([0]).collect();
        let g = GlobalAlloc(GMEM_MOVEABLE, b.len() * 2)?;
        let p = GlobalLock(g) as *mut u16;
        if p.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
        let _ = GlobalUnlock(g);
        let format = FORMATETC { cfFormat: CF_UNICODETEXT.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let medium = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: g }, ..Default::default() };
        // The object owns the memory from here on.
        data.SetData(&format, &medium, true)?;
        Ok(data)
    }
}

#[cfg(test)]
#[test]
fn query_continue_cancels_on_async_escape_and_keeps_drag_while_button_held() {
    let signal = Arc::new(Signal::default());
    let source: IDropSource = Source(signal.clone()).into();
    signal.cancel();
    assert_eq!(unsafe { source.QueryContinueDrag(false, MK_LBUTTON) }, DRAGDROP_S_CANCEL);
    assert_eq!(unsafe { source.QueryContinueDrag(false, MODIFIERKEYS_FLAGS(0)) }, DRAGDROP_S_CANCEL);
    assert_eq!(should_continue(false, false, MK_LBUTTON), S_OK);
    assert_eq!(should_continue(false, true, MK_LBUTTON), DRAGDROP_S_CANCEL);
    assert_eq!(should_continue(true, false, MK_LBUTTON), DRAGDROP_S_CANCEL);
    assert_eq!(should_continue(false, false, MK_LBUTTON | MK_RBUTTON), DRAGDROP_S_CANCEL);
    assert_eq!(should_continue(false, false, MK_LBUTTON | MK_MBUTTON), DRAGDROP_S_CANCEL);
    assert_eq!(should_continue(false, false, MODIFIERKEYS_FLAGS(0)), DRAGDROP_S_DROP);
}
