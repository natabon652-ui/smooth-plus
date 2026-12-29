//! The stash is already a newest-first backlog. Dispatch just one path, never queue pixels.
use super::{Link, Msg};
use smooth_core::stash::{Stash, StashItem, StashKind};
use smooth_platform::ocr;
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;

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
}
