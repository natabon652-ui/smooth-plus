//! Undo and redo history for settings changes. Kept only in memory while settings are open.
use crate::config::Config;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Maximum number of undo steps kept in memory.
pub const LIMIT: usize = 100;
/// Consecutive edits of the same control (keys, wheel, typing) merge within this window.
pub const MERGE: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq)]
struct Step<P, G> {
    before: Config,
    after: Config,
    page: P,
    group: Option<G>,
    at: Instant,
    sealed: bool,
}

/// Pure undo/redo stack that applies and reverses only the difference of each step via [`Config::also`].
#[derive(Clone, Debug)]
pub struct History<P, G> {
    past: VecDeque<Step<P, G>>,
    future: Vec<Step<P, G>>,
    /// Active pointer drag (slider, island chip, quick tile) merges regardless of duration until released.
    holding: Option<G>,
}

impl<P, G> Default for History<P, G> {
    fn default() -> Self {
        Self { past: VecDeque::new(), future: Vec::new(), holding: None }
    }
}

impl<P: Copy + PartialEq, G: PartialEq> History<P, G> {
    pub fn clear(&mut self) {
        self.past.clear();
        self.future.clear();
        self.holding = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo_len(&self) -> usize {
        self.past.len()
    }

    pub fn redo_len(&self) -> usize {
        self.future.len()
    }

    /// Start a drag gesture: seals any earlier step so this drag never merges into it.
    pub fn begin(&mut self, group: G) {
        self.seal();
        self.holding = Some(group);
    }

    /// Finish a drag gesture: seals the step so a later drag of the same control starts anew.
    pub fn end(&mut self) {
        if self.holding.take().is_some() {
            self.seal();
        }
    }

    /// Prevent the latest step from merging with future changes.
    pub fn seal(&mut self) {
        if let Some(last) = self.past.back_mut() {
            last.sealed = true;
        }
    }

    /// Record a settings change made on `page`. No-op changes create no step; a new change clears redo.
    pub fn record(&mut self, page: P, group: Option<G>, before: Config, after: Config, now: Instant) {
        if before == after {
            return;
        }
        let merge = match (self.past.back(), &group) {
            (Some(last), Some(g)) if !last.sealed && last.page == page && last.group.as_ref() == Some(g) => {
                self.holding.as_ref() == Some(g) || now.saturating_duration_since(last.at) <= MERGE
            }
            _ => false,
        };
        self.future.clear();
        if merge {
            let last = self.past.back_mut().unwrap();
            last.after = after;
            last.at = now;
            if last.before == last.after {
                self.past.pop_back();
            }
        } else {
            self.past.push_back(Step { before, after, page, group, at: now, sealed: false });
            while self.past.len() > LIMIT {
                self.past.pop_front();
            }
        }
    }

    /// Reverse the latest step on top of `current`, leaving unrelated changes intact.
    pub fn undo(&mut self, current: &Config) -> Option<(Config, P)> {
        self.holding = None;
        let mut step = self.past.pop_back()?;
        step.sealed = true;
        self.seal();
        let mut next = current.clone();
        next.also(&step.after, &step.before);
        let page = step.page;
        self.future.push(step);
        Some((next, page))
    }

    /// Re-apply the latest undone step on top of `current`, leaving unrelated changes intact.
    pub fn redo(&mut self, current: &Config) -> Option<(Config, P)> {
        self.holding = None;
        let mut step = self.future.pop()?;
        step.sealed = true;
        let mut next = current.clone();
        next.also(&step.before, &step.after);
        let page = step.page;
        self.past.push_back(step);
        Some((next, page))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Edge, Island, SetApp, SetPlace, Snap, Theme};

    fn edit(base: &Config, f: impl FnOnce(&mut Config)) -> Config {
        let mut c = base.clone();
        f(&mut c);
        c.repair();
        c
    }

    #[test]
    fn steps_undo_redo_and_drop_future_on_new_change() {
        let t0 = Instant::now();
        let mut h: History<u8, u8> = History::default();
        assert!(!h.can_undo() && !h.can_redo());

        let c0 = Config::default();
        // No-op creates no step.
        h.record(1, None, c0.clone(), c0.clone(), t0);
        assert!(!h.can_undo());

        let c1 = edit(&c0, |c| c.look.shadow = true);
        h.record(1, None, c0.clone(), c1.clone(), t0);
        let c2 = edit(&c1, |c| c.bar.edge = Edge::Top);
        h.record(2, None, c1.clone(), c2.clone(), t0);
        assert_eq!((h.undo_len(), h.redo_len()), (2, 0));

        // Undo back to c1 (remembering page 2), then back to c0 (page 1).
        let (u1, p1) = h.undo(&c2).unwrap();
        assert_eq!((p1, u1.bar.edge, u1.look.shadow), (2, c0.bar.edge, true));
        assert!(h.can_undo() && h.can_redo());

        let (u0, p0) = h.undo(&u1).unwrap();
        assert_eq!((p0, &u0), (1, &c0));
        assert!(!h.can_undo() && h.can_redo());
        assert!(h.undo(&u0).is_none());

        // Redo forward again.
        let (r1, rp1) = h.redo(&u0).unwrap();
        assert_eq!((rp1, &r1), (1, &c1));

        // A new change after undo drops the redo branch.
        let c3 = edit(&r1, |c| c.bar.gap = 20.0);
        h.record(3, None, r1.clone(), c3.clone(), t0);
        assert!(!h.can_redo());
        assert_eq!(h.undo_len(), 2);

        let (back, p) = h.undo(&c3).unwrap();
        assert_eq!((p, back.bar.gap, back.look.shadow), (3, c0.bar.gap, true));
    }

    #[test]
    fn slider_drag_and_timed_grouping() {
        let t0 = Instant::now();
        let mut h: History<u8, u8> = History::default();
        let c0 = Config::default();

        // A long pointer drag (> 1s) is still ONE step.
        h.begin(1);
        let c1 = edit(&c0, |c| c.bar.scale = 1.1);
        h.record(2, Some(1), c0.clone(), c1.clone(), t0);
        let c2 = edit(&c1, |c| c.bar.scale = 1.25);
        h.record(2, Some(1), c1.clone(), c2.clone(), t0 + Duration::from_secs(3));
        let c3 = edit(&c2, |c| c.bar.scale = 1.4);
        h.record(2, Some(1), c2.clone(), c3.clone(), t0 + Duration::from_secs(5));
        h.end();
        assert_eq!(h.undo_len(), 1);

        // Immediately starting a second drag of the same slider is a SECOND step.
        h.begin(1);
        let c4 = edit(&c3, |c| c.bar.scale = 1.2);
        h.record(2, Some(1), c3.clone(), c4.clone(), t0 + Duration::from_millis(5050));
        h.end();
        assert_eq!(h.undo_len(), 2);

        // Dragging away and back to the starting value creates no step.
        h.begin(1);
        let c5 = edit(&c4, |c| c.bar.scale = 1.5);
        h.record(2, Some(1), c4.clone(), c5.clone(), t0 + Duration::from_secs(6));
        h.record(2, Some(1), c5.clone(), c4.clone(), t0 + Duration::from_secs(6));
        h.end();
        assert_eq!(h.undo_len(), 2);

        // Arrow-key nudges within 1s merge into one step; after > 1s a new step starts.
        let k1 = edit(&c4, |c| c.bar.gap = 10.0);
        h.record(2, Some(2), c4.clone(), k1.clone(), t0 + Duration::from_secs(10));
        let k2 = edit(&k1, |c| c.bar.gap = 12.0);
        h.record(2, Some(2), k1.clone(), k2.clone(), t0 + Duration::from_millis(10_400));
        let k3 = edit(&k2, |c| c.bar.gap = 14.0);
        h.record(2, Some(2), k2.clone(), k3.clone(), t0 + Duration::from_millis(10_900));
        assert_eq!(h.undo_len(), 3);

        let k4 = edit(&k3, |c| c.bar.gap = 16.0);
        h.record(2, Some(2), k3.clone(), k4.clone(), t0 + Duration::from_millis(12_100));
        assert_eq!(h.undo_len(), 4);

        // Undoing seals the previous top step, so editing the same control right away does not merge into it.
        let (back, _) = h.undo(&k4).unwrap();
        assert_eq!(back.bar.gap, 14.0);
        let k5 = edit(&back, |c| c.bar.gap = 18.0);
        h.record(2, Some(2), back.clone(), k5.clone(), t0 + Duration::from_millis(11_000));
        assert_eq!(h.undo_len(), 4);
    }

    #[test]
    fn limit_caps_steps_at_100() {
        let t0 = Instant::now();
        let mut h: History<u8, u8> = History::default();
        let mut cur = Config::default();
        for i in 0..(LIMIT + 25) {
            let next = edit(&cur, |c| c.alerts.seconds = ((i % 50) + 2) as u32);
            h.record(1, None, cur, next.clone(), t0);
            cur = next;
        }
        assert_eq!(h.undo_len(), LIMIT);
        let mut count = 0;
        while let Some((prev, _)) = h.undo(&cur) {
            cur = prev;
            count += 1;
        }
        assert_eq!(count, LIMIT);
    }

    #[test]
    fn reverse_of_a_step_leaves_unrelated_later_changes_alone() {
        let t0 = Instant::now();
        let mut h: History<u8, u8> = History::default();
        let c0 = Config::default();

        // Step 1 in settings: change bar scale.
        let c1 = edit(&c0, |c| c.bar.scale = 1.35);
        h.record(1, None, c0.clone(), c1.clone(), t0);

        // Meanwhile on the bar (outside settings): user pins an app and drags an island.
        let mut live = edit(&c1, |c| {
            c.bar.pins = Some(vec!["Notes".into(), "Terminal".into()]);
            c.bar.order.retain(|i| *i != Island::Sound);
            c.bar.order.insert(0, Island::Sound);
            c.look.theme = Theme::Light;
        });
        let expected_pins = live.bar.pins.clone();
        let expected_order = live.bar.order.clone();

        // Undo reverses ONLY bar.scale and keeps bar pins, bar order and theme intact.
        let (undone, page) = h.undo(&live).unwrap();
        assert_eq!(page, 1);
        assert_eq!(undone.bar.scale, c0.bar.scale);
        assert_eq!(undone.bar.pins, expected_pins);
        assert_eq!(undone.bar.order, expected_order);
        assert_eq!(undone.look.theme, Theme::Light);

        // Redo re-applies ONLY bar.scale and still keeps unrelated changes intact.
        live = undone;
        let (redone, page) = h.redo(&live).unwrap();
        assert_eq!(page, 1);
        assert_eq!(redone.bar.scale, 1.35);
        assert_eq!(redone.bar.pins, expected_pins);
        assert_eq!(redone.bar.order, expected_order);
        assert_eq!(redone.look.theme, Theme::Light);
    }

    #[test]
    fn deleting_theme_and_set_can_be_undone_without_losing_later_edits() {
        let t0 = Instant::now();
        let mut h: History<u8, u8> = History::default();
        let mut c0 = Config::default();
        c0.look.tint = 0.8;
        assert!(c0.save_theme("Evening"));
        c0.edit_screen("MON1", "Main", |s| s.preset = Some("Evening".into()));
        assert!(c0.add_set("Work", vec![SetApp { id: "Notes".into(), place: SetPlace { snap: Snap::Left, ..Default::default() } }]));
        c0.repair();

        // Delete theme, then delete set.
        let c1 = edit(&c0, |c| c.drop_theme("Evening"));
        h.record(10, None, c0.clone(), c1.clone(), t0);
        let c2 = edit(&c1, |c| c.drop_set("Work"));
        h.record(11, None, c1.clone(), c2.clone(), t0);

        // Unrelated bar change happens afterwards.
        let live = edit(&c2, |c| c.bar.locked = true);

        let (u1, p1) = h.undo(&live).unwrap();
        assert_eq!(p1, 11);
        assert!(u1.sets.contains_key("Work"));
        assert!(!u1.themes.contains_key("Evening"));
        assert!(u1.bar.locked);

        let (u2, p2) = h.undo(&u1).unwrap();
        assert_eq!(p2, 10);
        assert!(u2.themes.contains_key("Evening"));
        assert_eq!(u2.screens["MON1"].preset.as_deref(), Some("Evening"));
        assert!(u2.sets.contains_key("Work"));
        assert!(u2.bar.locked);
    }
}
