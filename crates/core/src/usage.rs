//! How much of an AI plan is used up, read from what the tools leave on this PC.
use crate::config::{Ai, Number, Seat};
use crate::date::{Date, DAY};
use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// What is limited, when it is not simply everything: a model, a feature.
    pub label: String,
    /// Per cent.
    pub used: f32,
    /// Unix seconds; 0 when nobody said.
    pub resets_at: i64,
    pub length: i64,
}

/// One account somewhere.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Stays the same from one reading to the next, whoever did the reading.
    pub id: String,
    pub name: String,
    /// Whose service it is; may be the same as the name.
    pub maker: String,
    pub windows: Vec<Window>,
    /// When the numbers were written, Unix seconds.
    pub seen: i64,
    /// How often a limit can still be reset by hand.
    pub spare: u32,
}

/// Something worth telling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    NearlyOut,
    Fresh,
}
const NEARLY: f32 = 90.0;

/// What happened between two readings of the same limit, in per cent.
pub fn turn(was: f32, is: f32) -> Option<Turn> {
    match (was >= NEARLY, is >= NEARLY) {
        (false, true) => Some(Turn::NearlyOut),
        (true, false) if is < was / 2.0 => Some(Turn::Fresh),
        _ => None,
    }
}

impl Window {
    /// The window as of `now`: after its reset nothing is used.
    pub fn current(&self, now: i64) -> Window {
        let over = self.resets_at > 0 && now >= self.resets_at;
        Window { used: if over { 0.0 } else { self.used }, ..self.clone() }
    }
    /// How much of its time has gone by, 0–1.
    pub fn gone(&self, now: i64) -> Option<f32> {
        let left = self.resets_at - now;
        (self.length > 0 && left > 0 && left <= self.length).then_some(1.0 - left as f32 / self.length as f32)
    }
    /// In how many seconds it will be used up, if things go on like this and that is before the reset.
    pub fn runs_out(&self, now: i64) -> Option<i64> {
        let left = self.resets_at - now;
        let gone = self.length - left;
        // The first moments of a window say little about the rest.
        if left <= 0 || gone <= self.length / 20 || self.used <= 1.0 {
            return None;
        }
        let empty = ((100.0 - self.used) * gone as f32 / self.used) as i64;
        (empty < left).then_some(empty.max(0))
    }
}

impl Plan {
    /// The one number that stands for the whole plan.
    pub fn main(&self, which: Number, now: i64) -> Option<Window> {
        // A limit on everything says more than one on a single model.
        let whole: Vec<_> = self.windows.iter().filter(|w| w.label.is_empty()).collect();
        let from = if whole.is_empty() { self.windows.iter().collect() } else { whole };
        let from = from.into_iter().map(|w| w.current(now));
        match which {
            Number::Fullest => from.max_by(|a, b| a.used.total_cmp(&b.used)),
            Number::Session => from.min_by_key(|w| w.length),
            Number::Week => from.min_by_key(|w| (w.length - 7 * DAY).abs()),
        }
    }
}

/// Where each account is shown. Unless told otherwise, the first account of each of the first three
/// services is on the bar.
pub fn seats(cfg: &Ai, plans: &[Plan]) -> Vec<Seat> {
    let mut makers: Vec<&str> = vec![];
    plans
        .iter()
        .map(|p| {
            let first = !makers.contains(&p.maker.as_str());
            if first {
                makers.push(&p.maker);
            }
            cfg.accounts.get(&p.id).copied().unwrap_or(if first && makers.len() <= 3 { Seat::Bar } else { Seat::Panel })
        })
        .collect()
}

/// The same account can be read in more than one way: keep the newest numbers, in the order of first sight.
pub fn merge(all: Vec<Plan>) -> Vec<Plan> {
    let mut out: Vec<Plan> = vec![];
    for p in all {
        match out.iter_mut().find(|o| o.id == p.id) {
            Some(o) if p.seen > o.seen => *o = p,
            Some(_) => {}
            None => out.push(p),
        }
    }
    out
}

fn num(v: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|k| v.get(k)).and_then(|x| x.as_f64().or_else(|| x.as_str()?.parse().ok()))
}
/// Whole seconds, within reason: what is read may be anything.
fn secs(n: f64) -> i64 {
    n.clamp(0.0, 1e11) as i64
}
fn length(minutes: Option<f64>) -> i64 {
    secs(minutes.unwrap_or(0.0) * 60.0)
}
/// A moment as Unix seconds, or written out: `2026-12-26T17:50:51.000Z`.
fn moment(v: &Value) -> Option<i64> {
    if let Some(n) = v.as_f64() {
        // Some count in thousandths.
        return Some(secs(if n > 1e11 { n / 1000.0 } else { n }));
    }
    text_moment(v.as_str()?)
}

fn text_moment(s: &str) -> Option<i64> {
    let day = Date::parse(s.get(..10)?)?;
    let part = |r: std::ops::Range<usize>| s.get(r).and_then(|x| x.parse::<i64>().ok());
    let mut t = day.days() * DAY;
    if s.len() > 10 {
        t += part(11..13)? * 3600 + part(14..16)? * 60 + part(17..19).unwrap_or(0);
    }
    // `+02:00` at the end.
    let zone = s.len().checked_sub(6).and_then(|i| s.get(i..)).filter(|z| s.len() > 19 && z.starts_with(['+', '-']) && z.as_bytes()[3] == b':');
    if let Some(z) = zone {
        let away = z.get(1..3)?.parse::<i64>().ok()? * 3600 + z.get(4..6)?.parse::<i64>().ok()? * 60;
        t -= if z.starts_with('-') { -away } else { away };
    }
    Some(t)
}

/// What Claude Code passes to a status line command on stdin.
pub fn claude(json: &str, seen: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let limits = v.get("rate_limits")?;
    let win = |k: &str, length: i64| {
        let w = limits.get(k)?;
        Some(Window { label: String::new(), used: num(w, &["used_percentage"])? as f32, resets_at: secs(num(w, &["resets_at"])?), length })
    };
    let windows: Vec<_> = [win("five_hour", 5 * 3600), win("seven_day", 7 * DAY)].into_iter().flatten().collect();
    (!windows.is_empty()).then(|| Plan { id: "claude".into(), name: "Claude".into(), maker: "Claude".into(), windows, seen, spare: 0 })
}

/// What `claude -p /usage` prints. `now` is on the user's clock, `offset` is how far that is ahead of UTC.
pub fn claude_report(text: &str, now: i64, offset: i64) -> Option<Plan> {
    let windows: Vec<Window> = text
        .lines()
        .filter_map(|line| {
            let (what, rest) = line.trim().split_once(": ")?;
            let (label, length) = if what == "Current session" {
                (String::new(), 5 * 3600)
            } else {
                let model = what.strip_prefix("Current week (")?.strip_suffix(')')?;
                (if model == "all models" { String::new() } else { model.into() }, 7 * DAY)
            };
            let used = rest.split_once("% used")?.0.trim().parse().ok()?;
            let resets_at = rest.split_once("resets ").and_then(|r| reset(r.1, now)).map_or(0, |t| t - offset);
            Some(Window { label, used, resets_at, length })
        })
        .collect();
    claude_plan(windows, now - offset)
}

fn claude_plan(windows: Vec<Window>, seen: i64) -> Option<Plan> {
    (!windows.is_empty()).then(|| Plan { id: "claude".into(), name: "Claude".into(), maker: "Claude".into(), windows, seen, spare: 0 })
}

#[derive(Deserialize)]
struct ClaudeFile {
    #[serde(rename = "cachedUsageUtilization")]
    cache: Option<ClaudeReading>,
}

#[derive(Deserialize)]
struct ClaudeReading {
    #[serde(rename = "fetchedAtMs")]
    fetched_at_ms: i64,
    utilization: ClaudeWindows,
}

#[derive(Deserialize)]
struct ClaudeWindows {
    five_hour: Option<ClaudeWindow>,
    seven_day: Option<ClaudeWindow>,
    seven_day_opus: Option<ClaudeWindow>,
    seven_day_sonnet: Option<ClaudeWindow>,
}

#[derive(Deserialize)]
struct ClaudeWindow {
    utilization: Option<f32>,
    utilization_precise: Option<f32>,
    resets_at: Option<String>,
}

pub struct ClaudeCache {
    fetched_at_ms: i64,
    plan: Plan,
}

/// Read just the usage cache from the supplied JSON stream.
pub fn claude_cache(json: impl std::io::Read) -> Option<ClaudeCache> {
    let ClaudeReading { fetched_at_ms, utilization } = serde_json::from_reader::<_, ClaudeFile>(json).ok()?.cache?;
    let windows = [
        (utilization.five_hour, "", 5 * 3600),
        (utilization.seven_day, "", 7 * DAY),
        (utilization.seven_day_opus, "Opus", 7 * DAY),
        (utilization.seven_day_sonnet, "Sonnet", 7 * DAY),
    ]
    .into_iter()
    .filter_map(|(w, label, length)| {
        let w = w?;
        let used = w.utilization_precise.or(w.utilization)?;
        let resets_at = w.resets_at.as_deref().and_then(text_moment).unwrap_or(0);
        Some(Window { label: label.into(), used, resets_at, length })
    })
    .collect();
    let plan = claude_plan(windows, fetched_at_ms.div_euclid(1000))?;
    Some(ClaudeCache { fetched_at_ms, plan })
}

impl ClaudeCache {
    pub fn fresh(&self, now_ms: i64) -> Option<Plan> {
        (self.fetched_at_ms > 0 && (0..=360_000).contains(&now_ms.saturating_sub(self.fetched_at_ms))).then(|| self.plan.clone())
    }

    /// Once the cache is stale, only its windows that have yet to reset can take over.
    pub fn fallback(mut self, now_ms: i64, kept: Option<Plan>) -> Option<Plan> {
        if self.fetched_at_ms <= 0 || self.fetched_at_ms > now_ms || kept.as_ref().is_some_and(|p| p.seen.saturating_mul(1000) >= self.fetched_at_ms) {
            return kept;
        }
        let now = now_ms.div_euclid(1000);
        self.plan.windows.retain(|w| w.resets_at > now);
        if self.plan.windows.is_empty() { kept } else { Some(self.plan) }
    }
}

/// `Dec 29, 7am (Asia/Novosibirsk)` or `9:59pm (…)`, as the next such moment on the user's clock.
fn reset(s: &str, now: i64) -> Option<i64> {
    let s = s.split('(').next()?.trim();
    let (day, time) = match s.rsplit_once(", ").or_else(|| s.rsplit_once(" at ")) {
        Some((d, t)) => (Some(d), t),
        None => (None, s),
    };
    let (clock, after) = match time.strip_suffix("am") {
        Some(c) => (c, 0),
        None => (time.strip_suffix("pm")?, 12),
    };
    let (h, m) = clock.split_once(':').unwrap_or((clock, "0"));
    let at = (h.parse::<i64>().ok()? % 12 + after) * 3600 + m.parse::<i64>().ok()? * 60;
    let today = Date::of(now);
    let Some(day) = day else {
        let t = today.days() * DAY + at;
        return Some(if t < now { t + DAY } else { t });
    };
    let (month, d) = day.split_once(' ')?;
    let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().position(|x| *x == month)? as u8 + 1;
    let d = d.parse().ok()?;
    let t = Date::new(today.y, month, d).days() * DAY + at;
    // In December a date in January is next year's.
    Some(if t < now - DAY { Date::new(today.y + 1, month, d).days() * DAY + at } else { t })
}

/// The last limits recorded in a Codex session file (one JSON object per line).
pub fn codex(jsonl: &str, seen: i64) -> Option<Plan> {
    jsonl.lines().rev().filter(|l| l.contains("rate_limits")).find_map(|l| {
        let v: Value = serde_json::from_str(l).ok()?;
        let limits = v.pointer("/payload/rate_limits").or_else(|| v.get("rate_limits"))?;
        let mut windows = vec![];
        for k in ["primary", "secondary"] {
            let Some(w) = limits.get(k).filter(|w| w.is_object()) else { continue };
            let long = num(w, &["window_minutes"]).map(|m| length(Some(m))).unwrap_or(if k == "primary" { 5 * 3600 } else { 7 * DAY });
            let resets_at = num(w, &["resets_at", "resetsAt", "reset_at"]).map(secs).or_else(|| num(w, &["resets_in_seconds"]).map(|t| seen + secs(t)))?;
            windows.push(Window { label: String::new(), used: num(w, &["used_percent", "usedPercent"])? as f32, resets_at, length: long });
        }
        (!windows.is_empty()).then(|| Plan { id: "codex".into(), name: "Codex".into(), maker: "Codex".into(), windows, seen, spare: 0 })
    })
}

/// One of the files in which T3 Code keeps what it knows about a provider.
pub fn t3(json: &str) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
    if v.get("enabled").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let limits = v.get("usageLimits")?;
    let windows: Vec<_> = limits
        .get("windows")?
        .as_array()?
        .iter()
        .filter_map(|w| {
            let label = w.get("label").and_then(Value::as_str).unwrap_or_default();
            Some(Window {
                label: if ["", "Session", "Weekly", "Monthly", "Overall"].contains(&label) { String::new() } else { label.into() },
                used: num(w, &["usedPercent"])? as f32,
                resets_at: w.get("resetsAt").and_then(moment).unwrap_or(0),
                length: length(num(w, &["windowDurationMins"])),
            })
        })
        .collect();
    let (driver, instance) = (text("driver"), text("instanceId"));
    let maker = match driver {
        "claudeAgent" => "Claude".into(),
        "opencode" => "OpenCode".into(),
        d => crate::i18n::capital(d),
    };
    let id = match instance {
        "claudeAgent" => "claude",
        "" => driver,
        i => i,
    };
    if windows.is_empty() || id.is_empty() {
        return None;
    }
    Some(Plan {
        id: id.into(),
        name: if text("displayName").is_empty() { maker.clone() } else { text("displayName").into() },
        maker,
        windows,
        seen: limits.get("checkedAt").and_then(moment).unwrap_or(0),
        spare: limits.pointer("/resetCredits/availableCount").and_then(Value::as_u64).unwrap_or(0) as u32,
    })
}

/// Numbers somebody writes down for us: one account, a list of them, or `{"accounts": […]}`.
/// `{"name": "…", "windows": [{"label": "…", "used": 42, "of": 100, "resets_at": …, "minutes": 10080}]}`
pub fn own(json: &str, from: &str, seen: i64) -> Vec<Plan> {
    if let Some(p) = t3(json) {
        return vec![p];
    }
    let Ok(v) = serde_json::from_str::<Value>(json) else { return vec![] };
    let list = match v.get("accounts").unwrap_or(&v) {
        Value::Array(a) => a.clone(),
        one => vec![one.clone()],
    };
    let plan = |v: &Value| {
        let name = v.get("name")?.as_str()?.to_string();
        let one = |w: &Value| {
            let of = num(w, &["of"]).filter(|o| *o > 0.0).unwrap_or(100.0);
            Some(Window {
                label: w.get("label").and_then(Value::as_str).unwrap_or_default().into(),
                used: (num(w, &["used"])? / of * 100.0).clamp(0.0, 100.0) as f32,
                resets_at: w.get("resets_at").and_then(moment).unwrap_or(0),
                length: length(num(w, &["minutes"])),
            })
        };
        let windows: Vec<_> = v.get("windows")?.as_array()?.iter().filter_map(one).collect();
        let seen = v.get("seen").and_then(moment).unwrap_or(seen);
        (!windows.is_empty()).then(|| Plan { id: format!("{from}#{name}"), maker: name.clone(), name, windows, seen, spare: 0 })
    };
    list.iter().filter_map(plan).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn win(used: f32, resets_at: i64, length: i64) -> Window {
        Window { label: String::new(), used, resets_at, length }
    }
    #[test]
    fn reads_claude() {
        let p = claude(r#"{"model":{},"rate_limits":{"five_hour":{"used_percentage":34,"resets_at":1000},"seven_day":{"used_percentage":58.5,"resets_at":2000}}}"#, 5).unwrap();
        assert_eq!(p.windows, [win(34.0, 1000, 18000), win(58.5, 2000, 7 * DAY)]);
        assert_eq!(claude(r#"{"rate_limits":{}}"#, 0), None);
        assert_eq!(claude("nope", 0), None);
    }
    #[test]
    fn reads_the_usage_command() {
        let now = Date::new(2026, 12, 26).days() * DAY + 19 * 3600;
        let p = claude_report("x\nCurrent session: 0% used\nCurrent week (all models): 40% used · resets Dec 29, 7am (Asia/Novosibirsk)\nCurrent week (Opus): 5% used · resets 9:59pm (Asia/Novosibirsk)", now, 7 * 3600).unwrap();
        let week = Date::new(2026, 12, 29).days() * DAY;
        assert_eq!(p.windows[0], win(0.0, 0, 5 * 3600));
        assert_eq!(p.windows[1], win(40.0, week, 7 * DAY));
        assert_eq!(p.windows[2].label, "Opus");
        assert_eq!(p.windows[2].resets_at, Date::new(2026, 12, 26).days() * DAY + 21 * 3600 + 59 * 60 - 7 * 3600);
        assert_eq!(claude_report("Not logged in", now, 0), None);
    }
    const CLAUDE_CACHE: &[u8] = br#"{
        "unrelated": {"fetchedAtMs": 1},
        "cachedUsageUtilization": {
            "fetchedAtMs": 43200123,
            "accountUuid": "made-up",
            "utilization": {
                "seven_day_sonnet": {"utilization": 12, "resets_at": "1970-01-02T00:00:00Z"},
                "seven_day_opus": {"utilization": 9, "resets_at": "1970-01-02T00:00:00Z"},
                "seven_day": {"utilization": 42, "utilization_precise": null, "resets_at": "1970-01-01T22:30:00-03:30"},
                "five_hour": {"utilization": 24, "utilization_precise": 23.8, "resets_at": "1970-01-01T16:30:00+02:30"},
                "seven_day_other": {"utilization": 99}
            }
        }
    }"#;
    #[test]
    fn reads_claude_cache_like_a_report() {
        let cache = claude_cache(CLAUDE_CACHE).unwrap();
        let p = cache.fresh(43_200_123).unwrap();
        let report = claude_report(
            "Current session: 23.8% used, resets 2pm\nCurrent week (all models): 42% used, resets Jan 2, 2am\nCurrent week (Opus): 9% used, resets Jan 2, 12am\nCurrent week (Sonnet): 12% used, resets Jan 2, 12am",
            43_200,
            0,
        );
        assert_eq!(Some(p), report);
    }
    #[test]
    fn ignores_missing_or_empty_claude_cache() {
        for json in [
            "{}",
            "{",
            r#"{"cachedUsageUtilization":null}"#,
            r#"{"cachedUsageUtilization":{"fetchedAtMs":1000,"utilization":{"five_hour":null,"seven_day":null}}}"#,
        ] {
            assert!(claude_cache(json.as_bytes()).is_none());
        }
        let json = br#"{"cachedUsageUtilization":{"fetchedAtMs":1000,"utilization":{"five_hour":null,"seven_day":{"utilization":0}}}}"#;
        assert_eq!(claude_cache(&json[..]).unwrap().fresh(1000).unwrap().windows, [win(0.0, 0, 7 * DAY)]);
    }
    #[test]
    fn checks_claude_cache_age_and_falls_back_to_the_newest_reading() {
        let fetched = 43_200_123;
        let cache = || claude_cache(CLAUDE_CACHE).unwrap();
        assert!(cache().fresh(fetched - 1).is_none());
        assert!(cache().fresh(fetched + 360_000).is_some());
        assert!(cache().fresh(fetched + 360_001).is_none());
        assert!(cache().fallback(fetched - 1, None).is_none());

        let first_reset = 14 * 3600 * 1000;
        let older = || claude_report("Current session: 8% used", 43_200, 0);
        let p = cache().fallback(first_reset, older()).unwrap();
        assert_eq!(p.windows.len(), 3);
        assert_eq!(p.windows[0], win(42.0, DAY + 2 * 3600, 7 * DAY));
        let newer = claude_report("Current session: 8% used", 43_201, 0);
        assert_eq!(cache().fallback(first_reset, newer.clone()), newer);
        assert_eq!(cache().fallback((DAY + 2 * 3600) * 1000, older()), older());
        assert!(cache().fallback((DAY + 2 * 3600) * 1000, None).is_none());
    }
    #[test]
    fn reads_the_last_codex_line() {
        let f = "{\"payload\":{\"type\":\"token_count\",\"rate_limits\":{\"primary\":{\"used_percent\":10.0,\"window_minutes\":300,\"resets_at\":50}}}}\n{\"x\":1}\n{\"payload\":{\"rate_limits\":{\"primary\":{\"used_percent\":46.0,\"window_minutes\":300,\"resets_at\":99},\"secondary\":{\"used_percent\":61.0,\"window_minutes\":10080,\"resets_in_seconds\":10}}}}\nbroken rate_limits";
        assert_eq!(codex(f, 100).unwrap().windows, [win(46.0, 99, 18000), win(61.0, 110, 7 * DAY)]);
    }
    const T3: &str = r#"{"displayName":"Work","driver":"cursor","instanceId":"cursor_work","enabled":true,"auth":{"x":1},"usageLimits":{"checkedAt":"1970-01-02T00:00:10.500Z","windows":[
        {"id":"a","kind":"monthly","label":"Other Models","usedPercent":100,"resetsAt":"1970-01-03T01:00:00.000Z","windowDurationMins":44640},
        {"id":"t","kind":"monthly","label":"Overall","usedPercent":66.6,"resetsAt":"1970-01-03T01:00:00.000Z","windowDurationMins":44640}],"resetCredits":{"availableCount":2}}}"#;
    #[test]
    fn reads_t3_code() {
        let p = t3(T3).unwrap();
        assert_eq!((p.id.as_str(), p.name.as_str(), p.maker.as_str(), p.seen, p.spare), ("cursor_work", "Work", "Cursor", DAY + 10, 2));
        assert_eq!(p.windows[1], win(66.6, 2 * DAY + 3600, 44640 * 60));
        assert_eq!(p.main(Number::Fullest, 0).unwrap().used, 66.6, "one model being used up is not the whole plan");
        assert_eq!(t3(r#"{"driver":"claudeAgent","instanceId":"claudeAgent","usageLimits":{"windows":[{"label":"Weekly","usedPercent":3}]}}"#).unwrap().id, "claude");
        for bad in ["", "[]", "{}", r#"{"driver":"x","usageLimits":{"windows":[],"unavailable":{}}}"#, &T3.replace("true", "false")] {
            assert_eq!(t3(bad), None, "{bad}");
        }
    }
    #[test]
    fn reads_what_people_write() {
        let p = own(r#"[{"name":"Budget","windows":[{"label":"Tokens","used":5,"of":20,"resets_at":"1970-01-02","minutes":60}]},{"name":"empty","windows":[]},7]"#, "f", 9);
        assert_eq!((p.len(), p[0].id.as_str(), p[0].windows[0].used, p[0].windows[0].resets_at, p[0].seen), (1, "f#Budget", 25.0, DAY, 9));
        assert_eq!(own(r#"{"accounts":[{"name":"A","windows":[{"used":300}]}]}"#, "f", 0)[0].windows[0].used, 100.0);
        assert_eq!(own(T3, "f", 0)[0].id, "cursor_work");
        assert!(own("{", "f", 0).is_empty() && own("{}", "f", 0).is_empty());
    }
    #[test]
    fn knows_moments() {
        let m = |s: &str| moment(&Value::String(s.into()));
        assert_eq!(m("1970-01-01T02:00:00+02:00"), Some(0));
        assert_eq!(m("1970-01-01T00:00:05.250Z"), Some(5));
        assert_eq!(moment(&serde_json::json!(1_700_000_000_000i64)), Some(1_700_000_000));
        assert_eq!((m("soon"), m("1970-01-01T"), m("ąęśćżźółnń")), (None, None, None));
    }
    #[test]
    fn the_newest_reading_counts() {
        let p = |id: &str, seen| Plan { id: id.into(), seen, ..Default::default() };
        let m = merge(vec![p("a", 1), p("b", 5), p("a", 3), p("b", 2)]);
        assert_eq!(m.iter().map(|p| (p.id.as_str(), p.seen)).collect::<Vec<_>>(), [("a", 3), ("b", 5)]);
    }
    #[test]
    fn one_account_of_each_service_is_on_the_bar() {
        let p = |id: &str, maker: &str| Plan { id: id.into(), maker: maker.into(), ..Default::default() };
        let all = [p("a", "A"), p("a2", "A"), p("b", "B"), p("c", "C"), p("d", "D")];
        let mut cfg = Ai::default();
        assert_eq!(seats(&cfg, &all), [Seat::Bar, Seat::Panel, Seat::Bar, Seat::Bar, Seat::Panel]);
        cfg.accounts = [("a".to_string(), Seat::Hidden), ("a2".to_string(), Seat::Bar)].into();
        assert_eq!(seats(&cfg, &all)[..2], [Seat::Hidden, Seat::Bar]);
    }
    #[test]
    fn predicts() {
        let w = win(80.0, 18000, 18000);
        assert!(w.runs_out(9000).is_some_and(|s| (s - 2250).abs() < 3));
        assert_eq!((w.current(18000).used, win(80.0, 0, 0).current(5).used), (0.0, 80.0));
        assert_eq!((w.gone(9000), w.gone(-1), w.gone(18000)), (Some(0.5), None, None));
        assert_eq!((win(30.0, 7 * DAY, 7 * DAY).runs_out(5 * DAY), win(9.0, 18000, 18000).runs_out(10), win(50.0, 0, 0).runs_out(5)), (None, None, None));
    }
    #[test]
    fn says_it_once() {
        assert_eq!([turn(89.0, 91.0), turn(91.0, 95.0), turn(95.0, 89.0), turn(95.0, 0.0), turn(0.0, 10.0)], [Some(Turn::NearlyOut), None, None, Some(Turn::Fresh), None]);
    }
}
