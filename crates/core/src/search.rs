//! Ranking for Start and Alt+Tab: accent-blind, forgiving, and fast enough to run on every key.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub fn fold(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'ą' | 'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'ć' | 'ç' | 'č' => 'c',
        'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ł' => 'l',
        'ń' | 'ñ' | 'ň' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => 'o',
        'ś' | 'š' | 'ß' => 's',
        'ú' | 'ù' | 'û' | 'ü' | 'ů' => 'u',
        'ź' | 'ż' | 'ž' => 'z',
        'ý' | 'ÿ' => 'y',
        c => c,
    }
}

/// Normalised search query used as the local lookup key: folded, trimmed, single spaces.
pub fn normalize_query(q: &str) -> String {
    q.split_whitespace().map(|w| w.chars().map(fold).collect::<String>()).collect::<Vec<_>>().join(" ")
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pick {
    pub count: u32,
    /// Timestamp (seconds) of the last selection.
    pub at: i64,
}

/// Local-only memory of what the user picked in Search, used to rank favourites higher.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchHistory {
    /// Normalised query → target key → pick count and last timestamp.
    pub queries: BTreeMap<String, BTreeMap<String, Pick>>,
    /// Overall selection frequency per target key.
    pub targets: BTreeMap<String, Pick>,
}

impl SearchHistory {
    const MAX_QUERIES: usize = 200;
    const MAX_PER_QUERY: usize = 12;
    const MAX_TARGETS: usize = 300;
    const MAX_QUERY_CHARS: usize = 80;

    pub fn is_empty(&self) -> bool {
        self.queries.is_empty() && self.targets.is_empty()
    }

    pub fn remembered_targets(&self) -> usize {
        self.targets.len()
    }

    pub fn clear(&mut self) {
        self.queries.clear();
        self.targets.clear();
    }

    /// Record that the user chose `target` while searching `query`.
    pub fn record(&mut self, query: &str, target: &str, now: i64) -> bool {
        let q = normalize_query(query);
        let target = target.trim();
        if q.is_empty() || q.chars().count() > Self::MAX_QUERY_CHARS || target.is_empty() {
            return false;
        }
        let target_key = target.to_lowercase();
        let entry = self.queries.entry(q).or_default();
        let p = entry.entry(target_key.clone()).or_default();
        p.count = p.count.saturating_add(1);
        p.at = now;
        if entry.len() > Self::MAX_PER_QUERY {
            if let Some(oldest) = entry.iter().min_by_key(|(_, v)| (v.at, v.count)).map(|(k, _)| k.clone()) {
                entry.remove(&oldest);
            }
        }
        let tp = self.targets.entry(target_key).or_default();
        tp.count = tp.count.saturating_add(1);
        tp.at = now;
        self.trim();
        true
    }

    fn trim(&mut self) {
        while self.queries.len() > Self::MAX_QUERIES {
            let oldest = self
                .queries
                .iter()
                .min_by_key(|(_, m)| m.values().map(|p| p.at).max().unwrap_or(i64::MIN))
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => {
                    self.queries.remove(&k);
                }
                None => break,
            }
        }
        while self.targets.len() > Self::MAX_TARGETS {
            let oldest = self.targets.iter().min_by_key(|(_, v)| (v.at, v.count)).map(|(k, _)| k.clone());
            match oldest {
                Some(k) => {
                    self.targets.remove(&k);
                }
                None => break,
            }
        }
    }

    /// Score bonus to add to a matching result based on prior selections.
    pub fn bonus(&self, query: &str, target: &str, now: i64) -> i32 {
        let q = normalize_query(query);
        if q.is_empty() || target.is_empty() {
            return 0;
        }
        let target_key = target.to_lowercase();
        let recency = |at: i64| -> i32 {
            let age = (now - at).max(0);
            if age < 3600 {
                120
            } else if age < 86_400 {
                80
            } else if age < 7 * 86_400 {
                40
            } else if age < 30 * 86_400 {
                15
            } else {
                0
            }
        };
        let exact = self.queries.get(&q).and_then(|m| m.get(&target_key)).map_or(0, |p| 260 + (p.count.min(15) as i32) * 30 + recency(p.at));
        let prefix = if exact == 0 {
            self.queries
                .iter()
                .filter(|(rq, _)| rq.starts_with(&q) || (q.chars().count() >= 2 && q.starts_with(rq.as_str())))
                .filter_map(|(_, m)| m.get(&target_key))
                .map(|p| 120 + (p.count.min(10) as i32) * 15 + recency(p.at) / 2)
                .max()
                .unwrap_or(0)
        } else {
            0
        };
        let general = self.targets.get(&target_key).map_or(0, |p| (p.count.min(20) as i32) * 8 + recency(p.at) / 4);
        if exact > 0 {
            exact + general / 2
        } else {
            prefix + general
        }
    }
}

/// Higher is better; `None` when `query` does not match. Every query word must match somewhere.
pub fn score(query: &str, name: &str) -> Option<i32> {
    let name: Vec<char> = name.chars().collect();
    let low: Vec<char> = name.iter().map(|&c| fold(c)).collect();
    let start = |i: usize| i == 0 || !low[i - 1].is_alphanumeric() || (name[i].is_uppercase() && name[i - 1].is_lowercase()) || (low[i].is_ascii_digit() && !low[i - 1].is_ascii_digit());
    let mut total = 0;
    let mut any = false;
    for word in query.split_whitespace() {
        any = true;
        let q: Vec<char> = word.chars().map(fold).collect();
        total += word_score(&q, &low, &start)?;
    }
    any.then_some(total - (low.len() as i32) / 4)
}

fn word_score(q: &[char], low: &[char], start: &dyn Fn(usize) -> bool) -> Option<i32> {
    let n = q.len();
    if n > low.len() {
        return None;
    }
    let mut best: Option<i32> = None;
    for i in 0..=low.len() - n {
        if low[i..i + n] == *q {
            let s = if i == 0 && n == low.len() {
                1000
            } else if i == 0 {
                800
            } else if start(i) {
                600
            } else {
                300 - i.min(40) as i32
            };
            best = best.max(Some(s + n as i32 * 4));
        }
    }
    if best.is_some() {
        return best;
    }
    // Initials: "vsc" finds Visual Studio Code.
    let initials: Vec<char> = (0..low.len()).filter(|&i| low[i].is_alphanumeric() && start(i)).map(|i| low[i]).collect();
    if n >= 2 && initials.starts_with(q) {
        return Some(500 + n as i32 * 4);
    }
    // Letters in order, starting at a word, without big holes.
    if n < 3 {
        return None;
    }
    (0..low.len())
        .filter(|&i| low[i] == q[0] && start(i))
        .filter_map(|s| {
            let (mut at, mut gaps) = (s, 0i32);
            for &c in &q[1..] {
                let next = low[at + 1..].iter().position(|&x| x == c)?;
                gaps += next as i32;
                at += next + 1;
            }
            (gaps <= n as i32).then_some(200 - gaps * 15)
        })
        .max()
}

/// `yt lofi` and friends. Returns the label and the address.
pub fn shortcut(query: &str) -> Option<(&'static str, String)> {
    let (key, rest) = query.trim().split_once(' ')?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let (name, base) = match key.to_lowercase().as_str() {
        "yt" => ("YouTube", "https://www.youtube.com/results?search_query="),
        "gh" => ("GitHub", "https://github.com/search?q="),
        "wiki" | "w" => ("Wikipedia", "https://en.wikipedia.org/w/index.php?search="),
        "maps" => ("Google Maps", "https://www.google.com/maps/search/"),
        "so" => ("Stack Overflow", "https://stackoverflow.com/search?q="),
        "crates" => ("crates.io", "https://crates.io/search?q="),
        _ => return None,
    };
    Some((name, format!("{base}{}", encode(rest))))
}

pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// `example.com/x` typed into search is an address, `file.txt` is not.
pub fn as_url(q: &str) -> Option<String> {
    let q = q.trim();
    if q.contains(char::is_whitespace) {
        return None;
    }
    if q.starts_with("https://") || q.starts_with("http://") {
        return (q.len() > 10).then(|| q.to_string());
    }
    let host = q.split('/').next()?;
    let tld = host.rsplit('.').next()?;
    let known = ["com", "org", "net", "io", "dev", "pl", "eu", "de", "uk", "app", "ai", "gg", "tv", "me", "co", "gov", "edu", "xyz", "rs"];
    (host.contains('.') && !host.starts_with('.') && known.contains(&tld)).then(|| format!("https://{q}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn best<'a>(q: &str, names: &[&'a str]) -> Option<&'a str> {
        names.iter().filter_map(|n| score(q, n).map(|s| (s, *n))).max_by_key(|x| x.0).map(|x| x.1)
    }
    #[test]
    fn ranks() {
        let apps = ["Visual Studio Code", "Discord", "Disk Cleanup", "Microsoft Edge", "Settings", "Źródło", "Paint 3D", "Notepad++", "Steam"];
        assert_eq!(best("disc", &apps), Some("Discord"));
        assert_eq!(best("vsc", &apps), Some("Visual Studio Code"));
        assert_eq!(best("code", &apps), Some("Visual Studio Code"));
        assert_eq!(best("zrodlo", &apps), Some("Źródło"));
        assert_eq!(best("edge mic", &apps), Some("Microsoft Edge"));
        assert_eq!(best("dscrd", &apps), Some("Discord"));
        assert_eq!(best("qqq", &apps), None);
        assert_eq!(best("", &apps), None);
        assert!(score("steam", "Steam") > score("steam", "Steam Support Center"));
    }
    #[test]
    fn urls_and_shortcuts() {
        assert_eq!(as_url("github.com/x").as_deref(), Some("https://github.com/x"));
        assert_eq!(as_url("notes.txt"), None);
        assert_eq!(as_url("hello world.com"), None);
        assert_eq!(shortcut("yt lo fi").unwrap().1, "https://www.youtube.com/results?search_query=lo%20fi");
        assert_eq!(encode("zażółć"), "za%C5%BC%C3%B3%C5%82%C4%87");
    }
    #[test]
    fn search_history_boosts_chosen_items_caps_size_and_clears() {
        let mut h = SearchHistory::default();
        assert!(h.is_empty());
        assert!(!h.record("   ", "app:notion", 1000));
        assert!(h.record("  No  ", "app:Notion", 1000));
        assert!(!h.is_empty());
        assert_eq!(h.remembered_targets(), 1);

        // Exact query gets the strongest boost, prefix query also gets a meaningful boost.
        let exact = h.bonus("no", "app:notion", 1060);
        let prefix = h.bonus("not", "app:notion", 1060);
        let other = h.bonus("zz", "app:notion", 1060);
        let unseen = h.bonus("no", "app:notepad", 1060);
        assert!(exact > prefix && prefix > other && other > 0 && unseen == 0);

        // Repeated choices increase priority further.
        h.record("no", "app:notion", 1100);
        assert!(h.bonus("no", "app:notion", 1120) > exact);

        // JSON round-trip preserves everything.
        let json = serde_json::to_string(&h).unwrap();
        let back: SearchHistory = serde_json::from_str(&json).unwrap();
        assert_eq!(back, h);

        // Clearing wipes everything.
        h.clear();
        assert!(h.is_empty());
        assert_eq!(h.bonus("no", "app:notion", 1200), 0);

        // History caps stored queries and targets cleanly.
        for i in 0..350 {
            h.record(&format!("q{i}"), &format!("app:{i}"), 1000 + i as i64);
        }
        assert!(h.queries.len() <= SearchHistory::MAX_QUERIES);
        assert!(h.targets.len() <= SearchHistory::MAX_TARGETS);
    }
}
