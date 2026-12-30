//! Search terms for settings. Keep the original and the translated labels together.
use std::collections::HashMap;
use std::sync::OnceLock;

fn fold(s: &str) -> String {
    s.to_lowercase().replace('ё', "е").replace("wi-fi", "wifi").replace("wi‑fi", "wifi")
}

fn labels(s: &str) -> String {
    static PAIRS: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    let pairs = PAIRS.get_or_init(|| {
        let mut map = HashMap::new();
        for (en, ru) in include_str!("ru.txt").lines().filter_map(|line| line.split_once(" = ")) {
            map.insert(en, ru);
            map.insert(ru, en);
        }
        map
    });
    fold(&format!("{s} {}", pairs.get(s).unwrap_or(&"")))
}

const GROUPS: &[&[&str]] = &[
    &["прозрачность", "стекло", "стекла", "glass", "transparency"],
    &["темнота", "тема", "theme", "dark"],
    &["автозагрузка", "автозапуск", "запускать вместе с windows", "startup", "start with windows"],
    &["громкость", "звук", "volume", "sound"],
    &["вайфай", "wifi", "вай-фай"],
    &["шрифт", "размер", "font", "typeface"],
    &["удалить", "очистить", "delete", "clear"],
    &["масштаб", "scale", "size of the bar"],
];

pub struct Query(Vec<Vec<String>>);

impl Query {
    pub fn new(s: &str) -> Self {
        Self(fold(s).split_whitespace().map(|word| {
            let mut terms = vec![word.to_owned()];
            if let Some(group) = GROUPS.iter().find(|g| g.contains(&word)) {
                terms.extend(group.iter().filter(|&&s| s != word).map(|s| s.to_string()));
            }
            terms
        }).collect())
    }

    pub fn score(&self, entry: &Entry) -> Option<usize> {
        if self.0.is_empty() { return None; }
        self.0.iter().try_fold(0, |sum, terms| {
            terms.iter().enumerate().filter_map(|(i, word)| {
                let score = if entry.title.contains(word) {
                    if entry.title.match_indices(word).any(|(at, _)| !entry.title[..at].ends_with(char::is_alphanumeric)) { 100 } else { 80 }
                } else if entry.detail.contains(word) { 40 }
                else if entry.path.contains(word) { 20 }
                else { return None };
                Some(score - if i == 0 { 0 } else { 10 })
            }).max().map(|best| sum + best)
        })
    }
}

pub struct Entry {
    title: String,
    detail: String,
    path: String,
}

impl Entry {
    pub fn include(&mut self, detail: &str) {
        self.detail.push(' ');
        self.detail.push_str(&labels(detail));
    }

    pub fn new(title: &str, sub: &str, options: &[&str], path: &[&str]) -> Self {
        let join = |parts: &[&str]| parts.iter().map(|s| labels(s)).collect::<Vec<_>>().join(" ");
        Self { title: labels(title), detail: format!("{} {}", labels(sub), join(options)), path: join(path) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words_can_span_fields() {
        let e = Entry::new("Shadow", "Мягкость", &["Тёмный"], &["Appearance"]);
        assert!(Query::new("  ТЕНЬ  мягк темн pear ").score(&e).is_some());
        assert!(Query::new("shadow xyz").score(&e).is_none());
        assert!(Query::new(" ").score(&e).is_none());
        let q = Query::new("shadow");
        assert!(q.score(&e) > q.score(&Entry::new("Other", "Shadow", &[], &[])));
    }
    #[test]
    fn aliases() {
        for (q, title) in [("автозагрузка", "Start with Windows"), ("вайфай", "Wi-Fi"), ("громкость", "Звук"), ("удалить", "Очистить")] {
            assert!(Query::new(q).score(&Entry::new(title, "", &[], &[])).is_some());
        }
    }
}
