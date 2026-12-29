//! Persistent alarms and stopwatch formatting.
//! Alarms run only while Windows is awake and the bar is running.
use crate::date::{minutes, Date};
use serde::{Deserialize, Serialize};

/// One saved alarm. `days == 0` means a one-shot alarm (disables itself after being dismissed).
/// Otherwise bits 0..7 stand for Monday..Sunday.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alarm {
    pub id: u64,
    pub hour: u8,
    pub minute: u8,
    pub label: String,
    pub enabled: bool,
    pub days: u8,
    /// Local minute (`local_secs.div_euclid(60)`) when this alarm last triggered, preventing repeats in the same minute.
    pub last_fired: i64,
}

impl Default for Alarm {
    fn default() -> Self {
        Self { id: 0, hour: 8, minute: 0, label: String::new(), enabled: true, days: 0, last_fired: -1 }
    }
}

impl Alarm {
    pub fn minutes(&self) -> i64 {
        self.hour as i64 * 60 + self.minute as i64
    }
}

/// A snoozed alarm waiting to ring again at `at` (local seconds).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snoozed {
    pub alarm_id: u64,
    pub hour: u8,
    pub minute: u8,
    pub label: String,
    pub at: i64,
}

/// All saved alarms, stored in `alarms.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alarms {
    pub items: Vec<Alarm>,
    pub next: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed: Option<Snoozed>,
    /// Further alarms that were snoozed while the first still waits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<Snoozed>,
}

/// What is due to ring right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trigger {
    pub id: u64,
    pub hour: u8,
    pub minute: u8,
    pub label: String,
    pub snoozed: bool,
}

impl Alarms {
    /// Parse `"7:30"`, `"07:30 Подъём"`, `"18.45 Meeting"`.
    pub fn parse_input(input: &str) -> Option<(u8, u8, String)> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return None;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let time = parts.next()?;
        let label = parts.next().map(str::trim).unwrap_or("").to_string();
        let (h, m) = time.split_once(':').or_else(|| time.split_once('.'))?;
        if h.is_empty() || h.len() > 2 || m.len() != 2 {
            return None;
        }
        let hour: u8 = h.parse().ok()?;
        let minute: u8 = m.parse().ok()?;
        if hour >= 24 || minute >= 60 {
            return None;
        }
        Some((hour, minute, label))
    }

    pub fn add(&mut self, hour: u8, minute: u8, label: String, days: u8) -> u64 {
        self.next = self.next.max(self.items.iter().map(|a| a.id).max().unwrap_or(0)) + 1;
        let id = self.next;
        self.items.push(Alarm { id, hour: hour.min(23), minute: minute.min(59), label, enabled: true, days: days & 0x7f, last_fired: -1 });
        self.sort();
        id
    }

    pub fn toggle(&mut self, id: u64) -> bool {
        let Some(a) = self.items.iter_mut().find(|a| a.id == id) else { return false };
        a.enabled = !a.enabled;
        if !a.enabled {
            self.wake(id);
        }
        true
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|a| a.id != id);
        self.wake(id);
        self.items.len() != before
    }

    pub fn snooze(&mut self, id: u64, hour: u8, minute: u8, label: String, local_now: i64, mins: i64) {
        self.wake(id);
        self.also.extend(self.snoozed.take());
        self.snoozed = Some(Snoozed { alarm_id: id, hour, minute, label, at: local_now + mins.clamp(1, 60) * 60 });
    }
    /// This one is not snoozed any more. Another that is takes the first place.
    fn wake(&mut self, id: u64) {
        self.snoozed.take_if(|s| s.alarm_id == id);
        self.also.retain(|s| s.alarm_id != id);
        if self.snoozed.is_none() {
            self.snoozed = self.also.pop();
        }
    }

    /// Dismiss a ringing alarm; one-shot alarms (`days == 0`) are automatically turned off.
    pub fn dismiss(&mut self, id: u64) {
        self.wake(id);
        if let Some(a) = self.items.iter_mut().find(|a| a.id == id) {
            if a.days == 0 {
                a.enabled = false;
            }
        }
    }

    /// Return an alarm that should ring at `local_secs`, marking it fired so it will not repeat in the same minute.
    /// Does not fire stale alarms missed while the computer was off or asleep.
    pub fn due(&mut self, local_secs: i64) -> Option<Trigger> {
        // Check a pending snooze first (fires within a 2-minute window; older stale snoozes are dropped).
        while let Some(s) = self.snoozed.iter().chain(&self.also).filter(|s| local_secs >= s.at).min_by_key(|s| s.at).cloned() {
            self.wake(s.alarm_id);
            if local_secs - s.at <= 120 {
                return Some(Trigger { id: s.alarm_id, hour: s.hour, minute: s.minute, label: s.label, snoozed: true });
            }
        }
        let local_min = local_secs.div_euclid(60);
        let cur_min = minutes(local_secs);
        let weekday = Date::of(local_secs).weekday();
        let bit = 1u8 << weekday;
        for a in &mut self.items {
            if !a.enabled || a.last_fired == local_min {
                continue;
            }
            if a.minutes() == cur_min && (a.days == 0 || (a.days & bit) != 0) {
                a.last_fired = local_min;
                return Some(Trigger { id: a.id, hour: a.hour, minute: a.minute, label: a.label.clone(), snoozed: false });
            }
        }
        None
    }

    fn sort(&mut self) {
        self.items.sort_by_key(|a| (a.hour, a.minute, a.id));
    }
}

/// Format stopwatch duration cleanly: `00:00` up to `59:59`, then `1:00:00`.
pub fn format_stopwatch(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

/// A stopwatch that survives a panel restart/reload.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeptStopwatch {
    pub elapsed_ms: u64,
    pub at: i64,
    pub running: bool,
}

impl KeptStopwatch {
    pub fn now_ms(&self, utc: i64) -> u64 {
        let extra = if self.running { (utc - self.at).max(0) as u64 * 1000 } else { 0 };
        self.elapsed_ms.saturating_add(extra)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_alarm_inputs_and_rejects_invalid_times() {
        assert_eq!(Alarms::parse_input("7:30"), Some((7, 30, String::new())));
        assert_eq!(Alarms::parse_input("07:05 Подъём"), Some((7, 5, "Подъём".into())));
        assert_eq!(Alarms::parse_input("23.59 Meeting with team"), Some((23, 59, "Meeting with team".into())));
        for bad in ["", "24:00", "7:60", "7:5", "abc", "12:", ":30"] {
            assert_eq!(Alarms::parse_input(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn alarm_fires_once_per_minute_snoozes_dismisses_and_persists() {
        let mut alarms = Alarms::default();
        let id = alarms.add(8, 30, "Работа".into(), 0);
        let day = Date::new(2026, 12, 29);
        let at_830 = day.at(8 * 60 + 30);

        // Before time: nothing.
        assert!(alarms.due(at_830 - 1).is_none());
        // At 08:30:00: fires once.
        let fired = alarms.due(at_830).expect("should fire");
        assert_eq!((fired.id, fired.hour, fired.minute, fired.label.as_str(), fired.snoozed), (id, 8, 30, "Работа", false));
        // Still 08:30:45: does not double-fire.
        assert!(alarms.due(at_830 + 45).is_none());

        // Snooze for 5 minutes and verify JSON round-trip (survives restart).
        alarms.snooze(id, 8, 30, "Работа".into(), at_830 + 10, 5);
        let wire = serde_json::to_string(&alarms).unwrap();
        let mut restored: Alarms = serde_json::from_str(&wire).unwrap();
        assert_eq!(restored, alarms);
        assert!(restored.due(at_830 + 5 * 60).is_none());
        let again = restored.due(at_830 + 5 * 60 + 10).expect("snoozed alarm fires");
        assert!(again.snoozed && again.id == id);

        // Dismiss one-shot alarm -> disabled.
        restored.dismiss(id);
        assert!(!restored.items[0].enabled);
    }

    #[test]
    fn several_alarms_can_be_snoozed_at_once() {
        let mut alarms = Alarms::default();
        let (a, b) = (alarms.add(8, 0, "A".into(), 0), alarms.add(8, 2, "B".into(), 0));
        let t = Date::new(2026, 12, 29).at(8 * 60);
        assert_eq!(alarms.due(t).unwrap().id, a);
        alarms.snooze(a, 8, 0, "A".into(), t, 5);
        assert_eq!(alarms.due(t + 120).unwrap().id, b);
        alarms.snooze(b, 8, 2, "B".into(), t + 120, 5);
        let mut alarms: Alarms = serde_json::from_str(&serde_json::to_string(&alarms).unwrap()).unwrap();
        assert_eq!(alarms.due(t + 300).unwrap().id, a);
        assert!(alarms.due(t + 301).is_none());
        assert_eq!(alarms.due(t + 420).unwrap().id, b);
        assert!(alarms.snoozed.is_none() && alarms.also.is_empty());
        // What an older version has written is read as it was.
        let old: Alarms = serde_json::from_str(r#"{"items":[],"next":3,"snoozed":{"alarm_id":2,"hour":7,"minute":0,"label":"","at":60}}"#).unwrap();
        assert!(old.snoozed.is_some() && old.also.is_empty());
    }

    #[test]
    fn stale_missed_alarm_during_sleep_does_not_ring_hours_later() {
        let mut alarms = Alarms::default();
        alarms.add(7, 0, "Утро".into(), 0);
        let day = Date::new(2026, 12, 29);
        // PC wakes up at 10:15: 07:00 alarm does not fire.
        assert!(alarms.due(day.at(10 * 60 + 15)).is_none());
    }

    #[test]
    fn stopwatch_formatting_and_persistence() {
        assert_eq!(format_stopwatch(0), "00:00");
        assert_eq!(format_stopwatch(65), "01:05");
        assert_eq!(format_stopwatch(3661), "1:01:01");
        let kept = KeptStopwatch { elapsed_ms: 5000, at: 100, running: true };
        assert_eq!(kept.now_ms(112), 17_000);
        assert_eq!(KeptStopwatch { running: false, ..kept }.now_ms(200), 5000);
    }
}
