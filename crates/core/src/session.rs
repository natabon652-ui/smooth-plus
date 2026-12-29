//! Remembers open windows across Windows restarts, restored only when the user asks.
use crate::date::Date;
use crate::sets::{plan_launch, Place, Plan, SetApp};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// One window captured from a Windows session.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedWin {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default)]
    pub place: Place,
    #[serde(default)]
    pub minimized: bool,
}

/// All open windows recorded during a single Windows logon session.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    /// Windows logon session id (`AuthenticationId`). Changes on every reboot or sign-in.
    pub session: u64,
    /// Local timestamp (seconds since 1970) when this snapshot was last updated.
    pub at: i64,
    /// Windows from front to back, at most one entry per app.
    pub windows: Vec<SavedWin>,
}

/// Live snapshot of the current Windows session plus the last non-empty snapshot from before reboot.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowHistory {
    pub current: Option<Snapshot>,
    pub previous: Option<Snapshot>,
}

impl WindowHistory {
    /// Called on startup. If a non-empty snapshot from an earlier Windows logon session is waiting in `current`,
    /// promote it to `previous`. Never launches anything automatically.
    /// Returns `true` if `history` changed and should be written to disk.
    pub fn begin_session(&mut self, session: u64, now_local: i64) -> bool {
        let should_roll = self.current.as_ref().is_some_and(|cur| {
            !cur.windows.is_empty()
                && if session != 0 && cur.session != 0 {
                    cur.session != session
                } else {
                    Date::of(cur.at) < Date::of(now_local)
                }
        });
        if should_roll {
            self.previous = self.current.take();
            true
        } else {
            false
        }
    }

    /// Record the currently open windows for the active Windows logon session.
    /// An empty list never wipes a saved snapshot (for example while apps are closing during shutdown).
    /// Returns `true` when the saved window list or placements changed.
    pub fn record(&mut self, session: u64, now_local: i64, raw: Vec<SavedWin>) -> bool {
        let windows = deduplicate(raw);
        if windows.is_empty() {
            return false;
        }
        // If the logon session somehow changed without `begin_session`, roll cleanly first.
        if self.current.as_ref().is_some_and(|cur| !cur.windows.is_empty() && session != 0 && cur.session != 0 && cur.session != session) {
            self.previous = self.current.take();
        }
        if let Some(cur) = &mut self.current {
            let same = |a: &SavedWin, b: &SavedWin| a.id == b.id && a.place == b.place && a.minimized == b.minimized;
            if cur.session == session && cur.windows.len() == windows.len() && cur.windows.iter().zip(&windows).all(|(a, b)| same(a, b)) {
                // A song or a video in a title changes all the time and is not worth writing to the disk. The names
                // of now go out with the next change that is.
                cur.windows = windows;
                return false;
            }
        }
        self.current = Some(Snapshot { session, at: now_local, windows });
        true
    }

    pub fn previous_windows(&self) -> &[SavedWin] {
        self.previous.as_ref().map_or(&[], |s| s.windows.as_slice())
    }

    pub fn remove_previous(&mut self, index: usize) -> bool {
        let Some(prev) = &mut self.previous else { return false };
        if index >= prev.windows.len() {
            return false;
        }
        prev.windows.remove(index);
        if prev.windows.is_empty() {
            self.previous = None;
        }
        true
    }

    pub fn clear_previous(&mut self) -> bool {
        self.previous.take().is_some()
    }
}

/// Keep at most one window per app (preferring the frontmost non-minimized window), preserving order.
pub fn deduplicate(raw: Vec<SavedWin>) -> Vec<SavedWin> {
    let mut visible_apps: HashSet<String> = HashSet::new();
    for w in &raw {
        let id = w.id.trim();
        if !id.is_empty() && !w.minimized {
            visible_apps.insert(id.to_lowercase());
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for mut w in raw {
        w.id = w.id.trim().to_owned();
        if w.id.is_empty() {
            continue;
        }
        let key = w.id.to_lowercase();
        if w.minimized && visible_apps.contains(&key) {
            continue;
        }
        if !seen.insert(key) {
            continue;
        }
        w.title = w.title.trim().to_owned();
        w.place.repair();
        out.push(w);
    }
    out
}

/// Build a launch/placement plan for saved session windows without re-launching already open apps.
pub fn plan_restore(saved: &[SavedWin], open: &[(isize, String)], starting: &[String]) -> Plan {
    let apps: Vec<SetApp> = saved.iter().map(|w| SetApp { id: w.id.clone(), place: w.place.clone() }).collect();
    plan_launch(&apps, open, starting)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sets::Snap;

    fn win(id: &str, title: &str, snap: Snap, minimized: bool) -> SavedWin {
        SavedWin { id: id.into(), title: title.into(), place: Place { snap, ..Default::default() }, minimized }
    }

    #[test]
    fn reboot_promotes_previous_and_double_empty_reboot_preserves_it() {
        let day1 = Date::new(2026, 12, 27).at(23 * 60 + 30);
        let day2 = Date::new(2026, 12, 28).at(9 * 60);
        let mut h = WindowHistory::default();

        // Day 1, Windows session 100.
        assert!(h.record(100, day1, vec![win("MSEdge", "Docs", Snap::Left, false), win("Terminal", "Rust", Snap::Right, false)]));
        // Same list does not rewrite disk.
        assert!(!h.record(100, day1 + 60, vec![win("MSEdge", "Docs", Snap::Left, false), win("Terminal", "Rust", Snap::Right, false)]));
        // Another title alone does not either, but it is known from then on.
        assert!(!h.record(100, day1 + 70, vec![win("MSEdge", "News", Snap::Left, false), win("Terminal", "Rust", Snap::Right, false)]));
        assert_eq!(h.current.as_ref().unwrap().windows[0].title, "News");
        // Empty list during shutdown never erases the snapshot.
        assert!(!h.record(100, day1 + 90, vec![]));
        assert_eq!(h.current.as_ref().unwrap().windows.len(), 2);

        // Reload in the same Windows session keeps current and does not roll.
        assert!(!h.begin_session(100, day1 + 120));
        assert!(h.previous.is_none());

        // Reboot into Windows session 200 -> promotes current to previous.
        assert!(h.begin_session(200, day2));
        assert!(h.current.is_none());
        assert_eq!(h.previous_windows().len(), 2);
        assert_eq!(h.previous_windows()[0].id, "MSEdge");

        // Second reboot (e.g. Windows Update) with no windows opened in session 200 -> previous stays intact!
        assert!(!h.begin_session(300, day2 + 300));
        assert_eq!(h.previous_windows().len(), 2);

        // Reload in session 300 after opening one new window still preserves previous until next reboot.
        assert!(h.record(300, day2 + 400, vec![win("Notes", "Todo", Snap::Full, false)]));
        assert!(!h.begin_session(300, day2 + 500));
        assert_eq!(h.previous_windows().len(), 2);
        assert_eq!(h.current.as_ref().unwrap().windows[0].id, "Notes");
    }

    #[test]
    fn deduplicate_prefers_visible_window_and_plan_restore_skips_open_apps() {
        let raw = vec![
            win("MSEdge", "Minimized tab", Snap::Left, true),
            win("MSEdge", "Active tab", Snap::Right, false),
            win("Discord", "Chat", Snap::Full, false),
            win("  ", "Ghost", Snap::Auto, false),
        ];
        let clean = deduplicate(raw);
        assert_eq!(clean.len(), 2);
        assert_eq!((clean[0].id.as_str(), clean[0].title.as_str(), clean[0].place.snap), ("MSEdge", "Active tab", Snap::Right));
        assert_eq!(clean[1].id, "Discord");

        // Discord auto-started after reboot; restoring yesterday's windows must not launch it again.
        let open = vec![(501, "discord".into())];
        let plan = plan_restore(&clean, &open, &[]);
        assert_eq!(plan.move_now.len(), 1);
        assert_eq!((plan.move_now[0].0, plan.move_now[0].1.as_str()), (501, "Discord"));
        assert_eq!(plan.start.len(), 1);
        assert_eq!(plan.start[0].0, "MSEdge");
    }

    #[test]
    fn individual_removal_and_clear_work_cleanly() {
        let mut h = WindowHistory::default();
        h.record(10, 1000, vec![win("A", "a", Snap::Left, false), win("B", "b", Snap::Right, false)]);
        h.begin_session(20, 2000);
        assert!(h.remove_previous(0));
        assert_eq!(h.previous_windows().len(), 1);
        assert_eq!(h.previous_windows()[0].id, "B");
        assert!(!h.remove_previous(5));
        assert!(h.remove_previous(0));
        assert!(h.previous.is_none());
        assert!(!h.clear_previous());
    }
}
