//! One appointment per occurrence. Only fingerprints and start times go to disk.
use crate::date::{self, DAY};
use crate::i18n::{plural, tr};
use crate::ics::{Event, Reminder};
use crate::store::OwnEvent;
use std::collections::BTreeMap;

pub type Seen = BTreeMap<u64, i64>;

pub struct Notice<'a> {
    pub key: u64,
    pub start: i64,
    pub delay: i64,
    pub title: &'a str,
    pub place: &'a str,
    pub link: Option<&'a str>,
    pub left: i64,
    pub all_day: bool,
}

pub fn https(text: &str) -> Option<&str> {
    text.split(|c: char| c.is_whitespace() || "<>\"'()".contains(c))
        .map(|s| s.trim_end_matches(['.', ',', ';', ']']))
        .find(|s| s.strip_prefix("https://").is_some_and(|rest| {
            let host = rest.split(['/', '?', '#']).next().unwrap_or("");
            !host.is_empty() && !host.contains('@') && !s.contains('\\') && !s.contains(char::is_control)
        }))
}

pub fn body(start: i64, left: i64, all_day: bool, place: &str, h24: bool) -> String {
    let mut line = if all_day {
        tr("All day").to_owned()
    } else {
        let when = if left > 0 {
            let n = (left as u64).div_ceil(60);
            format!("{} {}", tr("in"), plural(n, "minute", "minutes", ["минуту", "минуты", "минут"]))
        } else if left > -60 {
            tr("Starting now").to_owned()
        } else {
            tr("Already started").to_owned()
        };
        format!("{when} · {}", date::clock(date::minutes(start), h24))
    };
    if !place.is_empty() {
        line.push_str(" · ");
        line.push_str(place);
    }
    line
}

/// Zoned occurrences keep their UTC identity even when the local clock changes.
/// Floating events and all-day dates follow the local clock.
pub fn next<'a>(events: &'a [Event], own: &'a [OwnEvent], seen: &Seen, minutes: i64, utc: i64, local: &dyn Fn(i64) -> i64) -> Option<Notice<'a>> {
    if minutes < 0 { return None; }
    let now = local(utc);
    let mut best: Option<Notice> = None;
    let mut consider = |start: i64, all_day: bool, title: &'a str, place: &'a str, meta: Option<&'a Reminder>| {
        let absolute = meta.and_then(|m| m.utc);
        let wall = start.saturating_sub(now);
        let offset = meta.and_then(|m| m.offset).unwrap_or(-minutes.min(60) * 60);
        // Even a date-line change cannot promote a more distant candidate.
        if wall < -2 * DAY && absolute.is_none() { return; }
        let estimate = if all_day { wall.saturating_add(9 * 3600) } else { wall.saturating_add(offset) };
        if best.as_ref().is_some_and(|b| estimate.saturating_sub(2 * DAY) > b.delay) { return; }
        let left = match absolute {
            Some(t) => t - utc,
            // A reminder may fall just before a DST jump and the meeting just after it.
            // Check both offsets, using the earlier of two valid instants.
            None if !all_day && wall <= 400 * DAY => {
                let guess = utc + wall;
                [guess - 6 * 3600, guess + 6 * 3600].into_iter()
                    .map(|t| start - (local(t) - t))
                    .filter(|&t| local(t) == start)
                    .min().map_or(wall, |t| t - utc)
            }
            None => wall,
        };
        let delay = if all_day {
            estimate
        } else {
            left.saturating_add(offset)
        };
        let age_limit = if all_day { delay } else { left };
        if age_limit <= -600 || best.as_ref().is_some_and(|b| b.delay <= delay) { return; }
        let uid = meta.map_or("", |m| m.uid.as_str());
        let id = if uid.is_empty() { title } else { uid };
        let seed = absolute.unwrap_or(start) as u64 ^ (meta.is_some() as u64) << 63 ^ (all_day as u64) << 62;
        let key = id.bytes().fold(seed ^ 0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        if seen.contains_key(&key) { return; }
        let link = meta.and_then(|m| m.link.as_deref()).or_else(|| https(place)).or_else(|| https(title));
        best = Some(Notice { key, start: absolute.map_or(start, local), delay, title, place, link, left, all_day });
    };
    for e in events { consider(e.start, e.all_day, &e.title, &e.place, Some(&e.reminder)); }
    for e in own { consider(e.start, e.all_day.unwrap_or(e.start.rem_euclid(DAY) == 0), &e.title, "", None); }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::date::Date;
    use crate::ics;

    fn list(extra: &str) -> Vec<Event> {
        let d = Date::new(2026, 12, 30);
        ics::events(&format!("BEGIN:VEVENT\nUID:a\nSUMMARY:Call\nDTSTART:20261230T143000Z\n{extra}\nEND:VEVENT"), d, d.add(4), &|u| u)
    }

    #[test]
    fn repeat_move_restart_and_sleep() {
        let mut events = list("RRULE:FREQ=DAILY;COUNT=3\nEXDATE:20261231T143000Z");
        let t = events[0].start;
        let mut seen = Seen::new();
        let due = |v: &[Event], seen: &Seen, now| next(v, &[], seen, 10, now, &|u| u).map(|r| (r.delay, r.key));
        assert_eq!(due(&events, &seen, t - 660).unwrap().0, 60);
        let (delay, key) = due(&events, &seen, t + 599).unwrap();
        assert!(delay <= 0);
        assert_eq!(due(&events, &seen, t + 600).unwrap().0, 2 * DAY - 1200);
        seen.insert(key, t);
        let seen = serde_json::from_str(&serde_json::to_string(&seen).unwrap()).unwrap();
        assert_eq!(due(&events, &seen, t).unwrap().0, 2 * DAY - 600);
        assert!(due(&[], &seen, t).is_none());
        events[0].reminder.utc = Some(t + 900);
        assert_eq!(due(&events, &seen, t).unwrap().0, 300);
    }

    #[test]
    fn relative_alarm_overrides_default_and_follows_zone() {
        let events = list("BEGIN:VALARM\nTRIGGER;RELATED=END:-PT5M\nEND:VALARM\nBEGIN:VALARM\nTRIGGER;RELATED=START:-PT1H\nEND:VALARM\nURL:https://meet.example.org/a");
        let t = events[0].start;
        let seen = Seen::new();
        let r = next(&events, &[], &seen, 10, t - 3600, &|u| u + 7200).unwrap();
        assert_eq!((r.delay, r.start, r.link), (0, t + 7200, Some("https://meet.example.org/a")));
        assert!(https("http://example.org").is_none());
    }

    #[test]
    fn floating_meeting_across_clock_jump() {
        let own = [OwnEvent { title: "Call".into(), start: 3 * 3600 + 300, all_day: Some(false) }];
        let zone = |u| if u < 7200 { u } else { u + 3600 };
        let r = next(&[], &own, &Seen::new(), 10, 6900, &zone).unwrap();
        assert_eq!((r.delay, r.left), (0, 600));
    }

    #[test]
    fn old_home_and_midnight_event() {
        let cfg = crate::config::Config::parse("[home]\ncalendar = false\nfocus_minutes = 42");
        assert_eq!((cfg.home.calendar, cfg.home.focus_minutes, cfg.home.event_reminder), (false, 42, 10));
        let own: Vec<OwnEvent> = serde_json::from_str(r#"[{"title":"Day","start":86400}]"#).unwrap();
        assert!(next(&[], &own, &Seen::new(), 0, DAY, &|t| t).unwrap().all_day);
    }

    #[test]
    fn all_day_and_nearest() {
        let d = Date::new(2026, 12, 30);
        let own = [OwnEvent { title: "Day".into(), start: d.at(0), all_day: None }];
        let seen = Seen::new();
        assert!(next(&[], &own, &seen, -1, d.at(540), &|u| u).is_none());
        assert_eq!(next(&list(""), &own, &seen, 30, d.at(539), &|u| u).unwrap().delay, 60);
        assert!(next(&[], &own, &seen, 0, d.at(550), &|u| u).is_none());
    }
}
