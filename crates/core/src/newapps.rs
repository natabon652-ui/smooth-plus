//! Which apps are new here: when each was first seen in the list of Windows.
use std::collections::BTreeMap;

/// How long an app counts as recently added.
pub const FRESH: u64 = 7 * 24 * 3600;
/// An app gone this long and back again was installed anew; a shorter absence is an update.
const AWAY: u64 = 3600;

#[derive(Default, PartialEq, Debug)]
pub struct Seen {
    /// Id → when it was added (0: it was there from the start) and since when it is missing (0: present).
    apps: BTreeMap<String, (u64, u64)>,
}

impl Seen {
    pub fn parse(text: &str) -> Seen {
        let line = |l: &str| {
            let mut p = l.splitn(3, '\t');
            let (added, gone) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?);
            Some((p.next()?.to_string(), (added, gone)))
        };
        Seen { apps: text.lines().filter_map(line).collect() }
    }
    pub fn save(&self) -> String {
        self.apps.iter().map(|(id, (added, gone))| format!("{added}\t{gone}\t{id}\n")).collect()
    }
    /// Take in the list as it is now. Returns whether anything has changed.
    pub fn update(&mut self, ids: &[&str], now: u64) -> bool {
        let present: std::collections::HashSet<&str> = ids.iter().copied().collect();
        let known = self.apps.values().filter(|a| a.1 == 0).count();
        // A list that has lost half of everything was not read properly.
        if present.is_empty() || present.len() < known / 2 {
            return false;
        }
        let first = self.apps.is_empty();
        let mut changed = false;
        for (id, a) in self.apps.iter_mut() {
            if a.1 == 0 && !present.contains(id.as_str()) {
                a.1 = now;
                changed = true;
            }
        }
        for id in present {
            match self.apps.get_mut(id) {
                Some(a) if a.1 != 0 => {
                    if now.saturating_sub(a.1) > AWAY {
                        a.0 = now;
                    }
                    a.1 = 0;
                    changed = true;
                }
                Some(_) => {}
                None => {
                    self.apps.insert(id.to_string(), (if first { 0 } else { now }, 0));
                    changed = true;
                }
            }
        }
        changed
    }
    /// The apps added lately and still here, newest first.
    pub fn fresh(&self, now: u64) -> Vec<(String, u64)> {
        let mut v: Vec<(String, u64)> = self.apps.iter().filter(|(_, a)| a.0 > 0 && a.1 == 0 && now.saturating_sub(a.0) < FRESH).map(|(id, a)| (id.clone(), a.0)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_what_comes_later_is_new() {
        let mut s = Seen::default();
        assert!(s.update(&["a", "b"], 100));
        assert!(s.fresh(100).is_empty());
        assert!(s.update(&["a", "b", "c"], 200));
        assert_eq!(s.fresh(200), [("c".to_string(), 200)]);
        assert!(s.fresh(200 + FRESH).is_empty());
        assert_eq!(Seen::parse(&s.save()), s);
    }
    #[test]
    fn an_update_is_not_new_but_installing_again_is() {
        let mut s = Seen::default();
        s.update(&["a", "b", "c"], 100);
        s.update(&["a", "b"], 200);
        s.update(&["a", "b", "c"], 260);
        assert!(s.fresh(260).is_empty());
        s.update(&["a", "b"], 300);
        s.update(&["a", "b", "c"], 10_000);
        assert_eq!(s.fresh(10_000), [("c".to_string(), 10_000)]);
    }
    #[test]
    fn a_broken_list_changes_nothing() {
        let mut s = Seen::default();
        s.update(&["a", "b", "c", "d"], 100);
        assert!(!s.update(&[], 200));
        assert!(!s.update(&["a"], 200));
    }
}
