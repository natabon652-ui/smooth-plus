//! Finds one-time codes in notification text. Runs on this PC only.

const HINTS: &[&str] = &[
    "код",
    "одноразов",
    "подтверждени",
    "входа",
    "code",
    "otp",
    "one-time",
    "one time",
    "passcode",
    "verification",
    "verify",
    "login",
    "log in",
    "sign in",
    "sign-in",
    "2fa",
    "kod",
    "kodu",
    "kodem",
    "hasło jednorazowe",
    "weryfik",
    "logowani",
    "autoryz",
    "uwierzyteln",
    "código",
    "codigo",
    "codice",
    "bestätigung",
    "bestatigung",
];

fn plausible(tok: &str) -> bool {
    let n = tok.chars().count();
    let digits = tok.chars().filter(|c| c.is_ascii_digit()).count();
    if digits == n {
        return (4..=8).contains(&n) && !(n == 4 && (tok.starts_with("19") || tok.starts_with("20")));
    }
    // Mixed codes: 6-8 characters, upper case only, at least one digit.
    (6..=8).contains(&n) && digits >= 1 && tok.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// The clipboard may report the digits after the offer has already expired.
pub(crate) fn echo(text: &str, codes: &std::collections::HashSet<&str>) -> bool {
    if codes.is_empty() {
        return false;
    }
    let t = text.trim();
    if t.len() <= 16 {
        let compact: String = t.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
        if codes.contains(compact.as_str()) {
            return true;
        }
    }
    t.len() <= 4096 && find(t).is_some_and(|c| codes.contains(c.as_str()))
}

pub fn find(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    if !HINTS.iter().any(|h| low.contains(h)) {
        return None;
    }
    let hint_at = HINTS.iter().filter_map(|h| low.find(h)).min().unwrap_or(0);
    let hint_at = low[..hint_at].chars().count();
    let bytes: Vec<char> = text.chars().collect();
    let mut toks: Vec<(usize, String, bool)> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphanumeric() {
            let s = i;
            while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
                i += 1;
            }
            let money = s > 0 && matches!(bytes[s - 1], '$' | '€' | '£' | '#' | '.' | ',' | ':' | '/' | '+' | '@')
                || i < bytes.len() && matches!(bytes[i], ':' | '/' | '%' | '@')
                || i + 1 < bytes.len() && matches!(bytes[i], '.' | ',') && bytes[i + 1].is_ascii_digit();
            let bad = money && !(s > 0 && bytes[s - 1] == ':' && (s < 2 || !bytes[s - 2].is_ascii_digit()));
            toks.push((s, bytes[s..i].iter().collect(), bad));
        } else {
            i += 1;
        }
    }
    // A group of digits within a telephone number is not a separate code.
    for j in 0..toks.len() {
        if !toks[j].1.bytes().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let (mut a, mut b) = (toks[j].0, toks[j].0 + toks[j].1.len());
        let phone = |c: char| c.is_ascii_digit() || matches!(c, ' ' | '(' | ')' | '-' | '+');
        while a > 0 && phone(bytes[a - 1]) && toks[j].0 - a < 24 { a -= 1; }
        while b < bytes.len() && phone(bytes[b]) && b - toks[j].0 < 32 { b += 1; }
        if bytes[a..b].iter().filter(|c| c.is_ascii_digit()).count() > 8 {
            toks[j].2 = true;
        }
    }
    // "482 913" and "482-913" are one code.
    let mut cands: Vec<(usize, String)> = Vec::new();
    for w in toks.windows(2) {
        let d3 = |t: &str| t.len() == 3 && t.bytes().all(|c| c.is_ascii_digit());
        if d3(&w[0].1) && d3(&w[1].1) && w[1].0 == w[0].0 + 4 && !w[0].2 && !w[1].2 {
            cands.push((w[0].0, format!("{}{}", w[0].1, w[1].1)));
        }
    }
    cands.extend(toks.iter().filter(|t| !t.2 && plausible(&t.1)).map(|t| (t.0, t.1.clone())));
    // A four-digit year needs explicit context, e.g. "code: 2026" or "2026 is your code".
    for (at, t, bad) in &toks {
        if !bad && t.len() == 4 && t.bytes().all(|b| b.is_ascii_digit()) && !plausible(t) {
            let left: String = bytes[..*at].iter().collect::<String>().to_lowercase();
            let right: String = bytes[at + 4..].iter().take(24).collect::<String>().to_lowercase();
            if ["code", "code is", "код", "код входа", "код для входа", "код подтверждения", "otp", "kod", "pin"].iter()
                .any(|h| left.trim_end_matches([' ', ':', '-', '–', '\n']).ends_with(h))
                || right.starts_with(" is your") || right.starts_with(" — ваш код") {
                cands.push((*at, t.clone()));
            }
        }
    }
    cands.into_iter().min_by_key(|(at, c)| (c.len() != 6, (*at as i64 - hint_at as i64).abs())).map(|c| c.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds() {
        assert_eq!(find("Your login code is 482913").as_deref(), Some("482913"));
        assert_eq!(find("482 913 to Twój kod weryfikacyjny").as_deref(), Some("482913"));
        assert_eq!(find("Verification code: 7KQ2XM").as_deref(), Some("7KQ2XM"));
        assert_eq!(find("Kod: 0042. Ważny 10 minut").as_deref(), Some("0042"));
        assert_eq!(find("G-123456 is your Google verification code").as_deref(), Some("123456"));
    }
    #[test]
    fn years_and_phones() {
        assert_eq!(find("Код входа: 2026").as_deref(), Some("2026"));
        assert_eq!(find("Your code is 1999").as_deref(), Some("1999"));
        assert_eq!(find("Login by phone +1 (555) 123-4567"), None);
    }
    #[test]
    fn ignores() {
        for t in ["Meeting at 14:30 in room 204512", "Your code review is ready, 2026", "Kod rabatowy na zakupy za 199,99 zł", "Login from 192.168.1.10", "Order #123456 login to view"] {
            assert_eq!(find(t), None, "{t}");
        }
    }
}
