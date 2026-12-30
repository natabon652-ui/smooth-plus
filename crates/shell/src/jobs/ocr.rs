//! The stash is already a newest-first backlog. Dispatch just one path, never queue pixels.
use super::{Link, Msg};
use smooth_core::stash::{Stash, StashItem, StashKind};
use smooth_platform::{clipboard, ocr};
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextStage {
    Busy,
    Done,
    Empty,
    Changed,
    NoLanguage,
    Failed,
}

impl TextStage {
    pub fn linger(self) -> Duration {
        match self {
            Self::Busy => Duration::ZERO,
            Self::Done => Duration::from_millis(2200),
            Self::Empty | Self::Changed | Self::NoLanguage | Self::Failed => Duration::from_millis(3500),
        }
    }

    pub fn label(self) -> &'static str {
        use smooth_core::i18n::tr;
        match self {
            Self::Busy => tr("Reading text…"),
            Self::Done => tr("Copied"),
            Self::Empty => tr("No text found"),
            Self::Changed => tr("You already copied something else"),
            Self::NoLanguage => tr("No recognition language in Windows"),
            Self::Failed => tr("Could not read text"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextCopy {
    pub id: u64,
    pub token: u64,
    pub stage: TextStage,
    pub until: Option<Instant>,
}

impl TextCopy {
    pub fn preview(id: u64, stage: TextStage) -> Self {
        Self { id, token: 0, stage, until: None }
    }

    pub fn expired(&self, now: Instant) -> bool {
        self.until.is_some_and(|u| u <= now)
    }
}

pub struct TextReply {
    pub id: u64,
    pub token: u64,
    pub sequence: u32,
    pub result: Result<String, ocr::ReadError>,
}

/// Manages explicit user "Copy text" OCR requests, completely independent of the background
/// search queue and fullscreen suppression.
#[derive(Default)]
pub struct CopySlot {
    next: u64,
    active: Option<(u64, u64, Arc<AtomicBool>)>,
}

impl CopySlot {
    /// Start a request for `id`. Returns `None` if `id` is already being recognized;
    /// cancels any in-flight request for a different item.
    pub fn begin(&mut self, id: u64) -> Option<(u64, Arc<AtomicBool>)> {
        if let Some((cur, _, _)) = &self.active {
            if *cur == id {
                return None;
            }
        }
        if let Some((_, _, old)) = self.active.take() {
            old.store(true, Relaxed);
        }
        self.next += 1;
        let cancelled = Arc::new(AtomicBool::new(false));
        self.active = Some((id, self.next, cancelled.clone()));
        Some((self.next, cancelled))
    }

    /// Cancel an active request if its item was removed from the stash.
    pub fn drop_missing(&mut self, stash: &Stash) -> bool {
        if let Some((id, _, _)) = &self.active {
            if stash.get(*id).is_none() {
                if let Some((_, _, old)) = self.active.take() {
                    old.store(true, Relaxed);
                }
                return true;
            }
        }
        false
    }

    /// Accept a worker reply only if it matches the currently active request and the item still exists.
    pub fn take_reply(&mut self, token: u64, id: u64, stash: &Stash) -> bool {
        let matches = self.active.as_ref().is_some_and(|(cur_id, cur_tok, _)| *cur_id == id && *cur_tok == token);
        if !matches {
            return false;
        }
        self.active = None;
        stash.get(id).is_some()
    }

    pub fn dispatch(&mut self, link: &Link, id: u64, path: String, sequence: u32) -> Option<TextCopy> {
        let (token, cancelled) = self.begin(id)?;
        let link = link.clone();
        let cancel = cancelled.clone();
        let launch = std::thread::Builder::new().name("copy-text-ocr".into()).spawn(move || {
            ocr::worker(|ready| {
                let result = if ready {
                    ocr::read_lines(&crate::app::file("stash"), Path::new(&path), || cancel.load(Relaxed))
                } else {
                    Err(ocr::ReadError::Failed)
                };
                link.send(Msg::CopiedText(TextReply { id, token, sequence, result }));
            });
        });
        if launch.is_err() {
            self.active = None;
            return None;
        }
        Some(TextCopy { id, token, stage: TextStage::Busy, until: None })
    }
}

/// Resolve an OCR reply into the final UI stage and the text that was written to the clipboard (if any).
pub fn resolve_copy_result(
    result: Result<String, ocr::ReadError>,
    write: impl FnOnce(&str) -> clipboard::WriteChecked,
) -> (TextStage, Option<String>) {
    match result {
        Err(ocr::ReadError::NoLanguage) => (TextStage::NoLanguage, None),
        Err(ocr::ReadError::Unavailable | ocr::ReadError::Failed) => (TextStage::Failed, None),
        Ok(text) if text.trim().is_empty() => (TextStage::Empty, None),
        Ok(text) => match write(&text) {
            clipboard::WriteChecked::Written => (TextStage::Done, Some(text)),
            clipboard::WriteChecked::Changed => (TextStage::Changed, None),
            clipboard::WriteChecked::Failed => (TextStage::Failed, None),
        },
    }
}

#[derive(Default)]
pub struct Queue {
    active: Option<Request>,
    failed: HashSet<u64>,
    // No need to rescan an idle history on every fullscreen check.
    idle: bool,
}

#[derive(Clone)]
struct Request {
    id: u64,
    path: String,
    cancelled: Arc<AtomicBool>,
}

pub struct Answer(Request, Option<String>);

fn candidate(i: &StashItem) -> Option<&str> {
    let (StashKind::Image(path), Some(p)) = (&i.kind, i.picture) else { return None };
    (p.shot && i.ocr.is_none() && ocr::fits(p.w, p.h, p.bytes)).then_some(path.as_str())
}

impl Request {
    fn current(&self, stash: &Stash) -> bool {
        stash.get(self.id).and_then(candidate) == Some(self.path.as_str())
    }

    fn run(&self) -> Option<String> {
        // Space out a burst of captures. In particular let the editor finish a stroke.
        std::thread::sleep(Duration::from_millis(350));
        let stop = || {
            if self.cancelled.load(Relaxed) {
                return true;
            }
            // Also covers foreground games on monitors without a bar.
            if ocr::fullscreen() {
                self.cancelled.store(true, Relaxed);
                return true;
            }
            false
        };
        ocr::read(&crate::app::file("stash"), Path::new(&self.path), stop)
    }
}

impl Queue {
    pub fn changed(&mut self) {
        self.idle = false;
    }

    fn next(&mut self, stash: &Stash, enabled: bool, covered: bool) -> Option<Request> {
        if let Some(job) = &self.active {
            if !enabled || covered || !job.current(stash) {
                job.cancelled.store(true, Relaxed);
            }
            // Even after cancellation wait for the worker to return before starting another.
            return None;
        }
        if !enabled || covered || self.idle {
            return None;
        }
        self.failed.retain(|id| stash.get(*id).is_some());
        for i in &stash.items {
            if let Some(path) = candidate(i).filter(|_| !self.failed.contains(&i.id)) {
                let job = Request { id: i.id, path: path.into(), cancelled: Default::default() };
                self.active = Some(job.clone());
                return Some(job);
            }
        }
        self.idle = true;
        None
    }

    pub fn dispatch(&mut self, link: &Link, stash: &Stash, enabled: bool, covered: bool) {
        let Some(job) = self.next(stash, enabled, covered) else { return };
        let link = link.clone();
        let launch = std::thread::Builder::new().name("screenshot-ocr".into()).spawn(move || {
            ocr::background(|ready| {
                let text = if ready { job.run() } else { None };
                link.send(Msg::Recognized(Answer(job, text)));
            });
        });
        if launch.is_err() {
            self.active = None;
        }
    }

    /// Reject stale replies even after a rapid off/on, a clear, or a full-screen transition.
    pub fn finish(&mut self, Answer(job, text): Answer, stash: &mut Stash, enabled: bool) -> bool {
        if !self.active.as_ref().is_some_and(|a| Arc::ptr_eq(&a.cancelled, &job.cancelled)) {
            return false;
        }
        self.active = None;
        if !enabled || job.cancelled.load(Relaxed) || !job.current(stash) {
            return false;
        }
        let Some(text) = text else {
            // A missing file or language pack must not cause an endless retry loop.
            self.failed.insert(job.id);
            return false;
        };
        if let Some(i) = stash.items.iter_mut().find(|i| i.id == job.id) {
            i.ocr = Some(text);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::stash::{Picture, Sort};

    fn pictures() -> Stash {
        let mut s = Stash::default();
        for (i, shot) in [true, true, false, true].into_iter().enumerate() {
            let w = if i == 3 { u32::MAX } else { 100 };
            s.push(StashKind::Image(format!("{i}.png")), 0, Some(Picture { w, h: 60, bytes: 42, shot }));
        }
        s
    }

    #[test]
    fn disabled_or_fullscreen_never_dispatches_and_cancels_in_flight() {
        let (mut q, mut s) = (Queue::default(), pictures());
        for (enabled, covered) in [(false, false), (true, true)] {
            assert!(q.next(&s, enabled, covered).is_none());
            let job = q.next(&s, true, false).unwrap();
            assert!(q.next(&s, enabled, covered).is_none());
            assert!(job.cancelled.load(Relaxed));
            assert!(q.next(&s, true, false).is_none());
            assert!(!q.finish(Answer(job, Some("late".into())), &mut s, true));
            assert!(s.items.iter().all(|i| i.ocr.is_none()));
        }
        let job = q.next(&s, true, false).unwrap();
        assert!(!q.finish(Answer(job, Some("late".into())), &mut s, false));
    }

    #[test]
    fn one_at_a_time_newest_first_no_duplicates_or_failed_retries() {
        let (mut q, mut s) = (Queue::default(), pictures());
        let job = q.next(&s, true, false).unwrap();
        assert_eq!(job.id, 2);
        assert!(q.next(&s, true, false).is_none());
        assert!(!q.finish(Answer(job, None), &mut s, true));
        let job = q.next(&s, true, false).unwrap();
        assert_eq!(job.id, 1);
        assert!(q.finish(Answer(job, Some("расписание".into())), &mut s, true));
        assert!(q.next(&s, true, false).is_none());
        assert_eq!(s.find_with_ocr("РАСПИСАНИЕ", Sort::All, true), [1]);
        assert!(s.find_with_ocr("расписание", Sort::All, false).is_empty());
        q.changed();
        assert!(q.next(&s, true, false).is_none());
    }

    #[test]
    fn deleted_capture_cannot_be_restored_by_a_late_answer() {
        let (mut q, mut s) = (Queue::default(), pictures());
        let job = q.next(&s, true, false).unwrap();
        s.clear();
        assert!(!q.finish(Answer(job, Some("obsolete".into())), &mut s, true));
        assert!(q.next(&s, true, false).is_none());
    }

    #[test]
    fn explicit_copy_deduplicates_cancels_on_delete_and_preserves_search_queue() {
        let (mut q, mut s) = (Queue::default(), pictures());
        let mut slot = CopySlot::default();

        // Explicit copy works independently while background search queue is active or paused.
        let search_job = q.next(&s, true, false).unwrap();
        let (t1, c1) = slot.begin(1).unwrap();
        // Clicking the same image again while busy does not start a second request.
        assert!(slot.begin(1).is_none());
        assert!(!c1.load(Relaxed));

        // Clicking a different image cancels the first and accepts only the newer token.
        let (t2, c2) = slot.begin(2).unwrap();
        assert!(c1.load(Relaxed));
        assert!(!c2.load(Relaxed));
        assert!(!slot.take_reply(t1, 1, &s));
        assert!(slot.take_reply(t2, 2, &s));
        assert!(!slot.take_reply(t2, 2, &s));

        // Deleting the item while busy cancels it and suppresses the late reply.
        let (t3, c3) = slot.begin(1).unwrap();
        s.remove(1);
        assert!(slot.drop_missing(&s));
        assert!(c3.load(Relaxed));
        assert!(!slot.take_reply(t3, 1, &s));

        // Search queue finishes normally afterwards.
        assert!(q.finish(Answer(search_job, Some("ok".into())), &mut s, true));
    }

    #[test]
    fn copy_outcome_respects_clipboard_sequence_and_errors() {
        let mut writes = 0;
        let (stage, copied) = resolve_copy_result(Ok("Line 1\nLine 2".into()), |text| {
            writes += 1;
            assert_eq!(text, "Line 1\nLine 2");
            clipboard::WriteChecked::Written
        });
        assert_eq!((stage, copied.as_deref(), writes), (TextStage::Done, Some("Line 1\nLine 2"), 1));

        // Clipboard changed while OCR was running: do not report Done or return text.
        let (stage, copied) = resolve_copy_result(Ok("Late text".into()), |_| clipboard::WriteChecked::Changed);
        assert_eq!((stage, copied), (TextStage::Changed, None));

        // Empty text and OCR errors never attempt to write the clipboard.
        let mut called = false;
        assert_eq!(resolve_copy_result(Ok("  \n ".into()), |_| { called = true; clipboard::WriteChecked::Written }), (TextStage::Empty, None));
        assert_eq!(resolve_copy_result(Err(ocr::ReadError::NoLanguage), |_| { called = true; clipboard::WriteChecked::Written }), (TextStage::NoLanguage, None));
        assert_eq!(resolve_copy_result(Err(ocr::ReadError::Failed), |_| { called = true; clipboard::WriteChecked::Written }), (TextStage::Failed, None));
        assert!(!called);

        let now = Instant::now();
        let copy = TextCopy { id: 1, token: 1, stage: TextStage::Done, until: Some(now + TextStage::Done.linger()) };
        assert!(!copy.expired(now));
        assert!(copy.expired(now + TextStage::Done.linger()));
    }
}
