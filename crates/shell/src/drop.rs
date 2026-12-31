//! The OLE drop target of one bar. Never call the source or touch the filesystem in DragOver.
use crate::drops::{self, Action, Map};
use crate::win::{push, Ev};
use smooth_core::i18n::tr;
use smooth_core::stash::StashKind;
use smooth_platform::{clipboard, util::hwnd};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::*;

#[implement(IDropTarget)]
struct Target {
    win: isize,
    bar: Rc<Bar>,
    helper: Option<IDropTargetHelper>,
}

#[derive(Default)]
pub struct Bar {
    map: RefCell<Map>,
    drag: RefCell<Option<Drag>>,
}

struct Drag {
    data: IDataObject,
    files: Vec<String>,
    regular: bool,
    volume: Option<String>,
    over: Option<(Action, String)>,
    changed: bool,
}

impl Drag {
    fn event(self, data: &IDataObject) -> Option<Ev> {
        match self.over?.0 {
            Action::Keep => stash(data, self.files).map(Ev::Keep),
            action => Some(Ev::Drop(action, self.files)),
        }
    }
}

impl Bar {
    pub fn publish(&self, screen: &crate::overlay::Overlay, st: &crate::state::State, covered: bool) {
        self.map.replace(Map::new(screen, st, covered));
    }
    pub fn active(&self) -> bool {
        self.drag.borrow().is_some()
    }
    pub fn regular_files(&self) -> bool {
        self.drag.borrow().as_ref().is_some_and(|d| d.regular)
    }
    // Called from the event queue, outside DragOver. SetData can call back into us.
    pub fn describe(&self) {
        let update = self.drag.borrow_mut().as_mut().and_then(|d| {
            std::mem::take(&mut d.changed).then(|| (d.data.clone(), d.over.clone()))
        });
        if let Some((data, over)) = update {
            describe(&data, over.as_ref());
        }
    }
}

fn format(cf: CLIPBOARD_FORMAT) -> FORMATETC {
    FORMATETC { cfFormat: cf.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

fn incoming(d: &IDataObject) -> Option<Drag> {
    incoming_with(d, crate::take::OURS.load(Relaxed))
}

fn incoming_with(d: &IDataObject, ours: bool) -> Option<Drag> {
    if ours {
        return None;
    }
    unsafe {
        let mut files = vec![];
        if d.QueryGetData(&format(CF_HDROP)) == S_OK {
            if let Ok(mut m) = d.GetData(&format(CF_HDROP)) {
                if m.tymed == TYMED_HGLOBAL.0 as u32 && !m.u.hGlobal.is_invalid() {
                    files = clipboard::dropped(HDROP(m.u.hGlobal.0));
                }
                ReleaseStgMedium(&mut m);
            }
        }
        if files.is_empty() && d.QueryGetData(&format(CF_UNICODETEXT)) != S_OK {
            return None;
        }
        Some(Drag { data: d.clone(), regular: drops::only_files(&files), volume: drops::volume(&files), files, over: None, changed: false })
    }
}

fn stash(data: &IDataObject, files: Vec<String>) -> Option<StashKind> {
    if !files.is_empty() {
        return Some(StashKind::Files(files));
    }
    unsafe {
        let mut m = data.GetData(&format(CF_UNICODETEXT)).ok()?;
        let text = if m.tymed == TYMED_HGLOBAL.0 as u32 && !m.u.hGlobal.is_invalid() {
            clipboard::text_in(m.u.hGlobal)
        } else { None };
        ReleaseStgMedium(&mut m);
        text.filter(|t| !t.trim().is_empty()).map(StashKind::Text)
    }
}

/// Explorer renders this next to the file image. Other sources may decline the format.
fn describe(data: &IDataObject, over: Option<&(Action, String)>) {
    let (image, message) = match over.map(|a| &a.0) {
        Some(Action::Keep) => (DROPIMAGE_COPY, tr("Keep in the clipboard")),
        Some(Action::Open(_) | Action::Store(_)) => (DROPIMAGE_LABEL, tr("Open with %1")),
        Some(Action::Copy(_)) => (DROPIMAGE_COPY, tr("Copy to %1")),
        Some(Action::Move(_)) => (DROPIMAGE_MOVE, tr("Move to %1")),
        None => (DROPIMAGE_INVALID, ""),
    };
    let wide = |text: &str| {
        let mut out = [0; 260];
        for (u, c) in out.iter_mut().take(259).zip(text.encode_utf16()) { *u = c; }
        out
    };
    let desc = DROPDESCRIPTION { r#type: image, szMessage: wide(message), szInsert: wide(over.map_or("", |a| a.1.as_str())) };
    unsafe {
        let cf = RegisterClipboardFormatW(CFSTR_DROPDESCRIPTION);
        if cf == 0 { return }
        let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, size_of::<DROPDESCRIPTION>()) else { return };
        let mut m = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: g }, ..Default::default() };
        let p = GlobalLock(g).cast::<DROPDESCRIPTION>();
        if !p.is_null() {
            p.write(desc);
            let _ = GlobalUnlock(g);
            if data.SetData(&format(CLIPBOARD_FORMAT(cf as u16)), &m, true).is_ok() {
                return;
            }
        }
        ReleaseStgMedium(&mut m);
    }
}

impl Target {
    // Our picture already follows the pointer on the overlay. Keep the shell's
    // drag image and its calls into the data object for external drags only.
    fn drag_image(&self) -> Option<&IDropTargetHelper> {
        self.helper.as_ref().filter(|_| !crate::take::OURS.load(Relaxed))
    }

    fn over(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, allowed: DROPEFFECT) -> DROPEFFECT {
        let mut current = self.bar.drag.borrow_mut();
        let Some(d) = current.as_mut() else { return DROPEFFECT_NONE };
        let next = self.bar.map.borrow().at(pt.x, pt.y, d.regular, d.volume.as_deref(), keys, allowed);
        if next != d.over {
            d.over = next;
            d.changed = true;
        }
        match d.over {
            Some((Action::Move(_), _)) => DROPEFFECT_MOVE,
            Some(_) => DROPEFFECT_COPY,
            None => DROPEFFECT_NONE,
        }
    }
    fn finish(&self) -> Option<Drag> {
        let d = self.bar.drag.take()?;
        push(Ev::Drag(self.win, None));
        if d.over.is_some() || d.changed {
            describe(&d.data, None);
        }
        Some(d)
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        self.bar.drag.replace(d.as_ref().and_then(incoming));
        unsafe {
            *out = self.over(keys, pt, *out);
            if let (Some(h), Some(d)) = (self.drag_image(), d.as_ref()) {
                let _ = h.DragEnter(hwnd(self.win), d, &POINT { x: pt.x, y: pt.y }, *out);
            }
        }
        if self.bar.active() {
            push(Ev::Drag(self.win, Some((pt.x, pt.y))));
        }
        Ok(())
    }
    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            *out = self.over(keys, pt, *out);
            if let Some(h) = self.drag_image() {
                let _ = h.DragOver(&POINT { x: pt.x, y: pt.y }, *out);
            }
        }
        if self.bar.active() {
            push(Ev::Drag(self.win, Some((pt.x, pt.y))));
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.finish();
        if let Some(h) = self.drag_image() {
            unsafe { let _ = h.DragLeave(); }
        }
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            *out = self.over(keys, pt, *out);
            if let (Some(h), Some(data)) = (self.drag_image(), d.as_ref()) {
                let _ = h.Drop(data, &POINT { x: pt.x, y: pt.y }, *out);
            }
            if let Some(event) = self.finish().and_then(|drag| drag.event(d.as_ref()?)) {
                // We perform the move ourselves. Never tell the source to delete originals,
                // especially when Windows has yet to ask about conflicts.
                if matches!(event, Ev::Drop(Action::Move(_), _)) {
                    *out = DROPEFFECT_NONE;
                }
                push(event);
            } else {
                *out = DROPEFFECT_NONE;
            }
        }
        Ok(())
    }
}

pub fn accept(win: isize, bar: &Rc<Bar>) {
    unsafe {
        let helper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { win, bar: bar.clone(), helper }.into();
        let _ = RegisterDragDrop(hwnd(win), &t);
    }
}
pub fn refuse(win: isize) {
    unsafe {
        let _ = RevokeDragDrop(hwnd(win));
    }
}

#[cfg(test)]
#[test]
fn files_directories_and_text_go_to_the_stash_on_islands_and_open_panels() {
    unsafe {
        OleInitialize(None).unwrap();
        let file = std::env::current_exe().unwrap();
        let dir = file.parent().unwrap().to_string_lossy().into_owned();
        for (cf, value) in [(CF_HDROP, file.to_string_lossy().into_owned()), (CF_HDROP, dir), (CF_UNICODETEXT, "Привет".into())] {
            let data: IDataObject = SHCreateDataObject(None, None, None).unwrap();
            let paths = cf == CF_HDROP;
            // DROPFILES with a UTF-16 path list, or a plain UTF-16 string.
            let mut words = if paths { vec![20u16, 0, 0, 0, 0, 0, 0, 0, 1, 0] } else { vec![] };
            words.extend(value.encode_utf16().chain([0, 0]));
            let g = GlobalAlloc(GMEM_MOVEABLE, words.len() * 2).unwrap();
            let p = GlobalLock(g).cast::<u16>();
            assert!(!p.is_null());
            std::ptr::copy_nonoverlapping(words.as_ptr(), p, words.len());
            let _ = GlobalUnlock(g);
            let m = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: g }, ..Default::default() };
            data.SetData(&format(cf), &m, true).unwrap();
            let bar = Rc::new(Bar::default());
            bar.map.replace(Map::with_panel(smooth_core::rect(0., 40., 300., 200.)));
            let target = Target { win: 17, bar: bar.clone(), helper: None };
            let expected = if paths { StashKind::Files(vec![value]) } else { StashKind::Text(value) };
            for y in [20, 80] {
                bar.drag.replace(incoming(&data));
                assert_eq!(target.over(MODIFIERKEYS_FLAGS(0), &POINTL { x: 10, y }, DROPEFFECT_COPY | DROPEFFECT_MOVE), DROPEFFECT_COPY);
                assert_eq!(target.finish().unwrap().event(&data), Some(Ev::Keep(expected.clone())));
                assert_eq!(crate::win::next(), Some(Ev::Drag(17, None)));
            }
        }
        OleUninitialize();
    }
}

#[cfg(test)]
#[test]
fn drag_leave_releases_files_and_cancels_the_hover() {
    unsafe {
        OleInitialize(None).unwrap();
        {
            let data: IDataObject = SHCreateDataObject(None, None, None).unwrap();
            assert!(incoming(&data).is_none());
            let bar = Rc::new(Bar::default());
            bar.drag.replace(Some(Drag {
                data, regular: true, files: vec![r"C:\photo.jpg".into()], volume: Some("C:".into()),
                over: Some((Action::Store("Paint!App".into()), "Paint".into())), changed: true,
            }));
            let target: IDropTarget = Target { win: 17, bar: bar.clone(), helper: None }.into();
            target.DragLeave().unwrap();
            assert!(!bar.active());
            assert_eq!(crate::win::next(), Some(Ev::Drag(17, None)));
            assert_eq!(crate::win::next(), None);
        }
        OleUninitialize();
    }
}

#[cfg(test)]
#[test]
fn our_own_drag_is_ignored_over_the_bar_without_saving_or_moving() {
    unsafe {
        OleInitialize(None).unwrap();
        {
            let file = std::env::current_exe().unwrap().to_string_lossy().into_owned();
            for (cf, value) in [(CF_HDROP, file), (CF_UNICODETEXT, "Привет".into())] {
                let data: IDataObject = SHCreateDataObject(None, None, None).unwrap();
                let mut words = if cf == CF_HDROP { vec![20u16, 0, 0, 0, 0, 0, 0, 0, 1, 0] } else { vec![] };
                words.extend(value.encode_utf16().chain([0, 0]));
                let g = GlobalAlloc(GMEM_MOVEABLE, words.len() * 2).unwrap();
                let p = GlobalLock(g).cast::<u16>();
                std::ptr::copy_nonoverlapping(words.as_ptr(), p, words.len());
                let _ = GlobalUnlock(g);
                let m = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: g }, ..Default::default() };
                data.SetData(&format(cf), &m, true).unwrap();

                let bar = Rc::new(Bar::default());
                bar.drag.replace(incoming_with(&data, true));
                assert!(!bar.active());
                bar.map.replace(Map::with_panel(smooth_core::rect(0., 0., 300., 200.)));
                let target: IDropTarget = Target { win: 17, bar: bar.clone(), helper: None }.into();
                let pt = POINTL { x: 20, y: 20 };
                let mut effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
                target.DragOver(MODIFIERKEYS_FLAGS(0), pt, &mut effect).unwrap();
                assert_eq!(effect, DROPEFFECT_NONE);
                let mut drop_effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
                target.Drop(&data, MODIFIERKEYS_FLAGS(0), pt, &mut drop_effect).unwrap();
                assert_eq!(drop_effect, DROPEFFECT_NONE);
                assert!(!bar.active());
                assert_eq!(crate::win::next(), None);
            }
        }
        OleUninitialize();
    }
}
