//! Keep only the clock across an interruption. Neither a saved time nor a PID
//! is evidence of a call: wait for a fresh observation in the same process.
use super::{Call, Discord};
use smooth_core::store::{self, KeptCall};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{CloseHandle, FILETIME, STILL_ACTIVE};
use windows::Win32::System::Threading::{GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

pub(super) const GAP: Duration = Duration::from_secs(120);
pub(super) const MISSES: Duration = Duration::from_secs(60);
const RESTART: Duration = Duration::from_secs(300);
const REFRESH: Duration = Duration::from_secs(30);

pub(super) fn created(pid: u32) -> Option<u64> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut birth = FILETIME::default();
        let mut code = 0;
        let alive = GetExitCodeProcess(handle, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
        let ok = alive && GetProcessTimes(handle, &mut birth, &mut FILETIME::default(), &mut FILETIME::default(), &mut FILETIME::default()).is_ok();
        let _ = CloseHandle(handle);
        ok.then_some((birth.dwHighDateTime as u64) << 32 | birth.dwLowDateTime as u64)
    }
}

fn utc_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

fn snapshot(c: &Call, now: Instant, seen_ms: u64) -> Option<KeptCall> {
    let since_ms = seen_ms.checked_sub(now.saturating_duration_since(c.since).as_millis() as u64)?;
    Some(KeptCall { pid: c.pid, created: c.created?, since_ms, seen_ms })
}

struct Pending {
    saved: KeptCall,
    // Preserve the exact monotonic start within this copy of the bar.
    local: Option<(Instant, Instant)>,
    limit: Duration,
}

impl Pending {
    fn start(&self, now: Instant, utc: u64) -> Option<Instant> {
        let s = self.saved;
        if s.since_ms == 0 || s.since_ms > s.seen_ms || Duration::from_millis(utc.checked_sub(s.seen_ms)?) > self.limit {
            return None;
        }
        if let Some((since, lost)) = self.local {
            return (now.saturating_duration_since(lost) <= self.limit).then_some(since);
        }
        now.checked_sub(Duration::from_millis(utc - s.since_ms))
    }
}

#[derive(Default)]
pub(super) struct Memory {
    path: Option<PathBuf>,
    pending: HashMap<u32, Pending>,
    checked: Option<Instant>,
}

impl Memory {
    pub(super) fn remember(&mut self, c: &Call, lost: Instant, limit: Duration) {
        // A grace deadline can be processed much later, e.g. on wake.
        let seen_ms = utc_ms().saturating_sub(lost.elapsed().as_millis() as u64);
        if let Some(saved) = snapshot(c, lost, seen_ms).filter(|s| created(s.pid) == Some(s.created)) {
            self.pending.insert(c.pid, Pending { saved, local: Some((c.since, lost)), limit });
        }
    }

    pub(super) fn forget(&mut self, pid: u32) -> bool {
        self.pending.remove(&pid).is_some()
    }

    pub(super) fn resume(&mut self, c: &mut Call) {
        let Some(p) = self.pending.remove(&c.pid) else { return };
        if c.created == Some(p.saved.created) {
            if let Some(start) = p.start(Instant::now().max(c.since), utc_ms()) {
                c.since = start.min(c.since);
            }
        }
    }

    fn read(&mut self, bytes: &[u8], now: Instant, utc: u64) {
        let Ok(records) = serde_json::from_slice::<Vec<KeptCall>>(bytes) else { return };
        for saved in records {
            let p = Pending { saved, local: None, limit: RESTART };
            if p.start(now, utc).is_some() && created(saved.pid) == Some(saved.created) {
                self.pending.insert(saved.pid, p);
            }
        }
    }
}

impl Discord {
    pub fn restore(&mut self, path: PathBuf) {
        if let Ok(bytes) = std::fs::read(&path) {
            self.memory.read(&bytes, Instant::now(), utc_ms());
        }
        self.memory.path = Some(path);
    }

    pub(super) fn save_times(&mut self, now: Instant) {
        self.memory.checked = Some(now);
        let Some(path) = &self.memory.path else { return };
        let utc = utc_ms();
        let records: Vec<_> = self.calls.iter().filter_map(|c| snapshot(c, now, utc))
            .chain(self.memory.pending.values().filter(|p| p.start(now, utc).is_some()).map(|p| p.saved))
            .collect();
        let _ = store::save(path, &records);
    }

    /// The existing second/minute ticks suffice even when Discord never changes its icon.
    pub fn maintain(&mut self, now: Instant) -> bool {
        if (self.calls.is_empty() && self.memory.pending.is_empty())
            || self.memory.checked.is_some_and(|t| now.saturating_duration_since(t) < REFRESH) {
            return false;
        }
        self.memory.checked = Some(now);
        let utc = utc_ms();
        let pending = self.memory.pending.len();
        self.memory.pending.retain(|pid, p| p.start(now, utc).is_some() && created(*pid) == Some(p.saved.created));
        let before = self.calls.len();
        self.calls.retain(|c| {
            let gone = c.created.is_some_and(|birth| match created(c.pid) {
                Some(current) => current != birth,
                None => !super::controls::process_alive(c.pid),
            });
            if gone {
                self.dev.remove(&c.pid);
                self.zed.remove(&c.pid);
            }
            !gone
        });
        if before != 0 || pending != self.memory.pending.len() {
            self.save_times(now);
        }
        before != self.calls.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::Sign;

    #[test]
    fn restart_waits_for_a_call_and_counts_the_gap() {
        let pid = std::process::id();
        let utc = utc_ms();
        let now = Instant::now();
        let mut old = Discord::default();
        old.observe_classic(pid, now, Some(Sign::Muted));
        let saved = snapshot(&old.calls[0], now + REFRESH, utc - 10_000).unwrap();
        let bytes = serde_json::to_vec(&[saved]).unwrap();
        for observe in [Discord::observe_classic, Discord::observe_dev_icon] {
            let mut d = Discord::default();
            d.memory.read(&bytes, now, utc);
            assert!(!d.active());
            observe(&mut d, pid, Instant::now(), Some(Sign::Speaking));
            let c = d.shown().unwrap();
            assert!(c.since.elapsed() >= Duration::from_secs(39));
            assert_eq!(c.sign, Some(Sign::Speaking));
        }
    }

    #[test]
    fn corrupt_future_inverted_expired_or_reused_pid_starts_anew() {
        let pid = std::process::id();
        let now = Instant::now();
        let utc = utc_ms();
        let saved = KeptCall { pid, created: created(pid).unwrap(), since_ms: utc - 310_000, seen_ms: utc - 300_000 };
        let mut memory = Memory::default();
        memory.read(&serde_json::to_vec(&[saved]).unwrap(), now, utc);
        assert!(memory.pending.contains_key(&pid)); // Exactly five minutes.
        for bad in [
            KeptCall { pid: 0, ..saved },
            KeptCall { created: saved.created + 1, ..saved },
            KeptCall { seen_ms: utc + 1, ..saved },
            KeptCall { since_ms: saved.seen_ms + 1, ..saved },
            KeptCall { seen_ms: saved.seen_ms - 1, ..saved },
        ] {
            let mut d = Discord::default();
            d.memory.read(&serde_json::to_vec(&[bad]).unwrap(), now, utc);
            assert!(d.memory.pending.is_empty());
            d.observe_classic(pid, now, Some(Sign::Connected));
            assert_eq!(d.shown().unwrap().since, now);
        }
        let mut d = Discord::default();
        d.memory.read(b"[{\"pid\":", now, utc);
        d.observe_dev_icon(pid, now, Some(Sign::Connected));
        assert_eq!(d.shown().unwrap().since, now);
    }

    #[test]
    fn sleep_does_not_end_an_active_call_or_extend_a_gap() {
        let pid = std::process::id();
        let mut d = Discord::default();
        let t = Instant::now();
        d.observe_classic(pid, t, Some(Sign::Connected));
        let first = d.memory.checked.unwrap();
        assert!(!d.expire(first + REFRESH - Duration::from_millis(1)));
        assert_eq!(d.memory.checked, Some(first));
        let wake = first + Duration::from_secs(3600);
        assert!(!d.expire(wake));
        assert_eq!(d.memory.checked, Some(wake));
        assert_eq!(d.shown().unwrap().since, t);
        d.stop();
        let p = &d.memory.pending[&pid];
        // Even if the monotonic clock stood still during sleep.
        assert_eq!(p.start(t, p.saved.seen_ms + 3_600_000), None);
    }
}
