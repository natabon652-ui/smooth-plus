//! Local clipboard heuristics. Never log the input or return the matched text.

fn token(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')
}

fn run(s: &[u8], min: usize) -> bool {
    s.get(..min).is_some_and(|b| b.iter().copied().all(token) && b.iter().any(u8::is_ascii_alphanumeric))
}

fn prefix(s: &[u8], start: &[u8], min: usize) -> bool {
    s.strip_prefix(start).is_some_and(|tail| run(tail, min))
}

fn starts(s: &[u8], word: &[u8]) -> bool {
    s.get(..word.len()).is_some_and(|v| v.eq_ignore_ascii_case(word))
}

fn assignment(s: &[u8], name: &[u8]) -> bool {
    if !starts(s, name) {
        return false;
    }
    let rest = match &s[name.len()..] {
        [b'"' | b'\'', rest @ ..] => rest,
        rest => rest,
    };
    let [b'=' | b':', tail @ ..] = rest.trim_ascii_start() else { return false };
    let value = tail.trim_ascii_start();
    let (value, quote) = match value {
        [q @ (b'\'' | b'"' | b'\x60'), rest @ ..] => (rest, Some(*q)),
        _ => (value, None),
    };
    // Bound lookahead even in a long chain of token=token=... assignments.
    let value = &value[..value.len().min(256)];
    let end = value.iter().position(|&b| {
        quote.map_or_else(|| b.is_ascii_whitespace() || b",;)}]\"'".contains(&b), |q| b == q)
    }).unwrap_or(value.len());
    let v = &value[..end];
    if v.len() < 8 || v.iter().filter(|&&b| b & 0xc0 != 0x80).take(8).count() < 8 {
        return false;
    }
    if matches!(v[0], b'<' | b'{' | b'=' | b'[') || v.starts_with(b"\x24{") || v.iter().all(|&b| b == v[0]) {
        return false;
    }
    if !v.iter().any(|b| b.is_ascii_digit() || b"!@#$%^&*+=~?".contains(b)) {
        return false;
    }
    if quote.is_none() && (v.contains(&b'[') || v.contains(&b'(') || v.contains(&b'<') || v[0] == b'$'
        || v.contains(&b'.') && v.iter().all(|&b| b.is_ascii_alphabetic() || matches!(b, b'_' | b'.'))) {
        return false;
    }
    ![b"your_" as &[u8], b"your-", b"replace_me", b"replace-me", b"example_", b"placeholder", b"insert_", b"change_me"]
        .iter().any(|name| starts(v, name))
        && ![b"password" as &[u8], b"undefined", b"api_key_here", b"yourtoken", b"yourpassword", b"changeme"]
            .iter().any(|name| v.eq_ignore_ascii_case(name))
}

fn field(s: &[u8]) -> bool {
    match s[0].to_ascii_lowercase() {
        b'p' => assignment(s, b"password") || assignment(s, b"passwd"),
        b's' => assignment(s, b"secret"),
        b't' => assignment(s, b"token"),
        b'a' => assignment(s, b"api_key") || assignment(s, b"api-key") || assignment(s, b"apikey") || bearer(s),
        0xd0 if s.len() >= 12 && matches!(s[1], 0x9f | 0xbf) => {
            // All Cyrillic spellings of пароль, including mixed case.
            std::str::from_utf8(&s[..12]).is_ok_and(|word| word.chars().flat_map(char::to_lowercase).eq("пароль".chars()))
                && assignment(s, &s[..12])
        }
        _ => false,
    }
}

fn bearer(s: &[u8]) -> bool {
    if !starts(s, b"authorization") {
        return false;
    }
    let Some(value) = s[13..].trim_ascii_start().strip_prefix(b":") else { return false };
    let value = value.trim_ascii_start();
    starts(value, b"bearer") && value.get(6).is_some_and(u8::is_ascii_whitespace)
        && value[6..].trim_ascii_start().get(..8).is_some_and(|s| s.iter().all(|&b| token(b) || b".~+/=".contains(&b)))
}

// Start at the first dot. Reading adjacent segments at most twice keeps a
// megabyte of base64 or repeated "eyJ" linear.
fn dotted(left: &[u8], right: &[u8]) -> bool {
    let n = left.iter().rev().take_while(|&&b| token(b)).count();
    let first = &left[left.len() - n..];
    if n >= 6 && first.starts_with(b"eyJ") && right.starts_with(b"eyJ") {
        let middle = right.iter().take_while(|&&b| token(b)).count();
        return middle >= 6 && right[middle..].strip_prefix(b".").is_some_and(|s| run(s, 6));
    }
    // Discord bot user ID, timestamp and signature.
    (23..=28).contains(&n) && matches!(first[0], b'M' | b'N' | b'O')
        && run(right, 6) && right.get(6) == Some(&b'.') && run(&right[7..], 25)
}

fn credentials(left: &[u8], right: &[u8]) -> bool {
    let len = left.iter().rev().take_while(|&&b| b.is_ascii_alphanumeric() || b"+.-".contains(&b)).count();
    if len == 0 || !left[left.len() - len].is_ascii_alphabetic() {
        return false;
    }
    let mut colon = None;
    for (i, &c) in right.iter().enumerate() {
        if c.is_ascii_whitespace() || b"/?#\\".contains(&c) {
            break;
        }
        if c == b':' && colon.is_none() {
            colon = Some(i);
        }
        if c == b'@' {
            return colon.is_some_and(|p| p > 0 && p + 1 < i)
                && right.get(i + 1).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'[');
        }
    }
    false
}

fn segment(s: &[u8], min: usize, digits: bool) -> Option<&[u8]> {
    let n = s.iter().take_while(|&&c| if digits { c.is_ascii_digit() } else { token(c) }).count();
    if n < min { return None }
    s[n..].strip_prefix(b"/")
}

fn webhook(s: &[u8]) -> bool {
    for site in [b"discord.com/api/" as &[u8], b"discordapp.com/api/"] {
        if starts(s, site) {
            let path = &s[site.len()..];
            let path = path.strip_prefix(b"v").and_then(|v| segment(v, 1, true)).unwrap_or(path);
            return path.strip_prefix(b"webhooks/").and_then(|p| segment(p, 12, true)).is_some_and(|tail| run(tail, 24));
        }
    }
    let site = b"hooks.slack.com/services/";
    starts(s, site) && segment(&s[site.len()..], 6, false).and_then(|s| segment(s, 6, false)).is_some_and(|s| run(s, 16))
}

fn known(left: &[u8], s: &[u8]) -> bool {
    match s[0] {
        b'-' if s.starts_with(b"-----BEGIN ") => {
            let label = &s[11..s.len().min(90)];
            label.starts_with(b"PRIVATE KEY-----") || label.windows(17).any(|w| w == b" PRIVATE KEY-----")
        }
        b'g' => matches!(s, [b'g', b'h', b'p' | b'o' | b'u' | b's' | b'r', b'_', tail @ ..] if run(tail, 30))
            || prefix(s, b"github_pat_", 30) || prefix(s, b"glpat-", 16),
        b's' => prefix(s, b"sk_live_", 16) || (!left.last().is_some_and(u8::is_ascii_alphanumeric) && prefix(s, b"sk-", 20)),
        b'r' => prefix(s, b"rk_live_", 16),
        b'w' => prefix(s, b"whsec_", 16),
        b'A' => (s.starts_with(b"AKIA") || s.starts_with(b"ASIA")) && s.get(4..20)
            .is_some_and(|t| t.iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()))
            || prefix(s, b"AIza", 35),
        b'y' => prefix(s, b"ya29.", 20),
        b'x' => matches!(s, [b'x', b'o', b'x', b'a' | b'b' | b'p' | b'r' | b's', b'-', tail @ ..] if run(tail, 20)),
        b'n' => prefix(s, b"npm_", 30),
        b'p' => prefix(s, b"pypi-", 24),
        b'h' | b'H' => prefix(s, b"hf_", 24) || webhook(s),
        b'd' | b'D' => webhook(s),
        b'S' => prefix(s, b"SG.", 22) && s.get(25) == Some(&b'.') && run(&s[26..], 32),
        b'm' => prefix(s, b"mfa.", 60),
        b'.' => dotted(left, &s[1..]),
        b':' if s.starts_with(b"://") => credentials(left, &s[3..]),
        b':' => (6..=12).contains(&left.iter().rev().take(13).take_while(|c| c.is_ascii_digit()).count()) && run(&s[1..], 30),
        _ => false,
    }
}

fn random_word(s: &[u8]) -> bool {
    if s.len() < 32 {
        return false;
    }
    let (mut lower, mut upper, mut digits, mut hex, mut seen) = (0, 0, 0, true, 0u128);
    let (mut prev, mut changes) = (0, 0);
    for &b in s {
        let class = match b {
            b'a'..=b'z' => { lower += 1; 1 }
            b'A'..=b'Z' => { upper += 1; 2 }
            b'0'..=b'9' => { digits += 1; 3 }
            b'-' | b'_' | b'+' | b'=' | b'!' | b'@' | b'#' | b'$' | b'%' | b'^' | b'&' | b'*' => 4,
            _ => return false,
        };
        changes += usize::from(prev != class);
        prev = class;
        seen |= 1u128 << b;
        hex &= b.is_ascii_hexdigit() || b == b'-';
    }
    !hex && lower > 0 && upper > 0 && digits > 0 && seen.count_ones() >= 12 && changes >= s.len() / 3
}

pub fn looks_secret(text: &str) -> bool {
    let bytes = text.trim().as_bytes();
    if starts(bytes, b"data:image/") && !bytes.iter().any(u8::is_ascii_whitespace) {
        return false;
    }
    for i in 0..bytes.len() {
        let s = &bytes[i..];
        if known(&bytes[..i], s) || (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) && field(s) {
            return true;
        }
    }
    random_word(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_formats_in_larger_text() {
        for (start, length) in [
            ("ghp_", 36), ("gho_", 36), ("ghu_", 36), ("ghs_", 36), ("ghr_", 36),
            ("github_pat_", 82), ("glpat-", 20), ("sk-", 48), ("sk-ant-", 90), ("sk-proj-", 60),
            ("sk_live_", 24), ("rk_live_", 24), ("whsec_", 32), ("AIza", 35), ("ya29.", 40),
            ("xoxa-", 36), ("xoxb-", 36), ("xoxp-", 36), ("xoxr-", 36), ("xoxs-", 36),
            ("npm_", 36), ("pypi-", 50), ("hf_", 34), ("mfa.", 84),
        ] {
            let payload = "B4aZ".repeat(length);
            assert!(looks_secret(&format!("скопировано [{start}{}] из файла", &payload[..length])), "{start}");
            assert!(!looks_secret(&format!("the {start}example option")), "{start}");
        }
        let part = "A".repeat(36);
        let cases: &[(&str, &str)] = &[
            ("-----BEGIN RSA PRIVATE KEY-----", "-----BEGIN RSA PUBLIC KEY-----"),
            ("-----BEGIN PRIVATE KEY-----", "-----BEGIN CERTIFICATE-----"),
            ("-----BEGIN OPENSSH PRIVATE KEY-----", "BEGIN PRIVATE KEY"),
            (&format!("AKIA{}", &part[..16]), "AKIAabcdefghijklmnop"),
            (&format!("ASIA{}", &part[..16]), "ASIA travel guide"),
            (&format!("SG.{}.{part}", &part[..22]), "SG.example.com"),
            (&format!("1234567890:{part}"), "1234567890:long_description"),
            (&format!("M{}.A1b2c3.{part}", &part[..23]), "Microsoft.Extensions.Configuration"),
            (&format!("https://discord.com/api/webhooks/123456789012345678/{part}"), "https://discord.com/api/webhooks/123456789012345678"),
            (&format!("https://hooks.slack.com/services/T12345678/B12345678/{part}"), "https://hooks.slack.com/services/help"),
            (&format!("eyJ{part}.eyJ{part}.{part}"), "eyJhbGciOiJIUzI1NiJ9.example.com"),
            (&format!("Authorization: Bearer {part}"), "Authorization: Bearer <token>"),
            ("postgres://alice:pass@db.local", "https://user@example.com:8000"),
        ];
        for &(yes, no) in cases {
            assert!(looks_secret(&format!("before\n{yes}\nafter")), "{yes}");
            assert!(!looks_secret(no), "{no}");
        }
    }

    #[test]
    fn assignments_and_placeholders() {
        for ordinary in [
            "token = next_token;", "token = tokens[0];", "secret = read_secret", "password: required field",
            r#""password": "Введите пароль""#, "password: string;", "пароль: неверный", "token: tokenizer",
            "password = request.password", "secret = read_secret(123)",
        ] {
            assert!(!looks_secret(ordinary), "{ordinary}");
        }
        for value in ["password=Qwerty123", r#"API_KEY: "a8f9-22bc-0091""#, "пароль: Солнце2024", "secret=LongWord!"] {
            assert!(looks_secret(value), "{value}");
        }
        for key in ["password", "passwd", "secret", "token", "API_KEY", "пароль", "ПАРОЛЬ"] {
            for sep in ["=", " : "] {
                assert!(looks_secret(&format!("export {key}{sep}abcde123")));
                assert!(looks_secret(&format!("\"{key}\"{sep}\"сложный пароль!\"")));
                for fake in ["short", "xxx", "xxxxxxxxxx", "your_token", "<long secret>", "null", "getSecret()", "env.get('KEY')", "\x24{ACCESS_TOKEN}", "пароль"] {
                    assert!(!looks_secret(&format!("{key}{sep}{fake}")), "{key} {fake}");
                }
            }
        }
    }

    #[test]
    fn random_word_only() {
        let random = "38vM0sLnX1Qo4aH8_k7PTfWt9u2L6eRn";
        assert!(looks_secret(random));
        for other in [
            format!("https://example.com/{random}"),
            format!(r"C:\Users\{random}"),
            format!("/usr/local/{random}"),
            format!("org.example.{random}"),
            format!("data:image/png;base64,{random}"),
            format!("let value = \"{random}\";"),
            "Af3B9e22-A1eB-4b9D-Bc01-0123456789ab".into(),
            "eAD439Bea11Cd22C24b743D1Abde130FaB7C".into(),
            "this_is_a_normal_variable_name_123".into(),
            "sk- is part of an ordinary sentence".into(),
            "https://example.com/task-change-the-user-preferences".into(),
            "fn update(token: Option<String>) {}".into(),
            "Это обычная заметка с числом 1234".into(),
        ] {
            assert!(!looks_secret(&other), "{other}");
        }
    }

    #[test]
    fn large_clipboard() {
        let mut sample = "let number = 1234; // обычный текст, example.org\n".repeat(20_000);
        assert!(sample.len() >= 1_000_000);
        let start = std::time::Instant::now();
        assert!(!looks_secret(&sample));
        let elapsed = start.elapsed();
        if !cfg!(debug_assertions) {
            assert!(elapsed < std::time::Duration::from_millis(50), "{elapsed:?}");
        }
        sample.push_str("password: not-a-placeholder-987");
        assert!(looks_secret(&sample));
    }
}
