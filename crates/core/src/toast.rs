//! What a notification says and shows, taken from its original text (XML).

/// Notification ids that arrived after the bar started and have not been looked at yet.
/// Kept in memory only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unseen {
    ids: Vec<u32>,
}

impl Unseen {
    /// Record a newly arrived notification id (`0` is ignored: internal messages are not tracked).
    pub fn arrive(&mut self, id: u32) -> bool {
        if id != 0 && !self.ids.contains(&id) {
            self.ids.push(id);
            true
        } else {
            false
        }
    }
    /// Keep only ids still present in Windows' notification list, dropping any removed or cleared there.
    pub fn retain_present(&mut self, present: &[u32]) -> bool {
        let before = self.ids.len();
        self.ids.retain(|id| present.contains(id));
        self.ids.len() != before
    }
    /// Mark one notification as looked at (clicked or dismissed).
    pub fn remove(&mut self, id: u32) -> bool {
        let before = self.ids.len();
        self.ids.retain(|x| *x != id);
        self.ids.len() != before
    }
    /// Mark all notifications as looked at (opening the notifications tab or clearing all).
    pub fn clear(&mut self) -> bool {
        let had = !self.ids.is_empty();
        self.ids.clear();
        had
    }
    pub fn count(&self) -> usize {
        self.ids.len()
    }
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
}

/// The words in it, one entry for each piece of text that is not empty.
pub fn lines(xml: &str) -> Vec<String> {
    let mut out = vec![];
    // Buttons and fields come after the visible part.
    let mut rest = &xml[..xml.find("</visual").unwrap_or(xml.len())];
    while let Some(i) = rest.find("<text") {
        rest = &rest[i + 5..];
        let Some(end) = end_of_tag(rest) else { break };
        let (tag, after) = (&rest[..end], &rest[end + 1..]);
        rest = after;
        if tag.ends_with('/') || !tag.is_empty() && !tag.starts_with(char::is_whitespace) {
            continue;
        }
        let Some(n) = after.find("</text") else { break };
        let words = match after[..n].trim().strip_prefix("<![CDATA[").and_then(|t| t.strip_suffix("]]>")) {
            Some(t) => t.trim().to_string(),
            None => plain(&after[..n]).trim().to_string(),
        };
        rest = &after[n..];
        if !words.is_empty() {
            // However a file ends its lines, XML has only one way.
            out.push(words.replace("\r\n", "\n"));
        }
    }
    out
}
/// A `>` inside of quotes does not end a tag.
fn end_of_tag(s: &str) -> Option<usize> {
    let mut quote = None;
    s.char_indices().find_map(|(i, c)| {
        match (quote, c) {
            (None, '>') => return Some(i),
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            _ => {}
        }
        None
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub input: String,
    pub placeholder: String,
    pub arguments: String,
}

/// Only direct children of toast/actions count. A quoted message, comment or CDATA
/// section can itself contain an example of a perfectly convincing reply button.
pub fn reply(xml: &str) -> Option<Reply> {
    if !xml.contains("<input") {
        return None;
    }
    let mut rest = xml;
    let mut path = Vec::new();
    let (mut inputs, mut buttons) = (vec![], vec![]);
    let mut found = false;
    while let Some((_, tag)) = rest.split_once('<') {
        if let Some((s, end)) = [("!--", "-->"), ("![CDATA[", "]]>"), ("?", "?>")].into_iter().find(|(s, _)| tag.starts_with(s)) {
            rest = tag[s.len()..].split_once(end)?.1;
            continue;
        }
        let end = end_of_tag(tag)?;
        rest = &tag[end + 1..];
        let tag = tag[..end].trim_end();
        if let Some(name) = tag.strip_prefix('/') {
            if path.pop()? != name {
                return None;
            }
            continue;
        }
        let open = tag.trim_end_matches('/');
        let (name, attrs) = open.split_at(open.find(char::is_whitespace).unwrap_or(open.len()));
        if path.is_empty() && (name != "toast" || found) {
            return None;
        }
        if path == ["toast"] && name == "actions" && std::mem::replace(&mut found, true) {
            return None;
        }
        if path == ["toast", "actions"] {
            match name {
                "input" if attr(attrs, "type")?.eq_ignore_ascii_case("text") => {
                    let id = attr(attrs, "id")?;
                    if id.trim().is_empty() || id.contains('\0') {
                        return None;
                    }
                    inputs.push((id, attr(attrs, "placeHolderContent").unwrap_or_default()));
                }
                "action" => buttons.push(attrs),
                _ => {}
            }
        }
        if !tag.ends_with('/') {
            path.push(name);
        }
    }
    if !path.is_empty() || inputs.is_empty() {
        return None;
    }
    let mut matched = None;
    let mut background = vec![];
    let mut hinted = false;
    for button in buttons {
        let kind = attr(button, "activationType").unwrap_or_else(|| "foreground".into());
        let hint = attr(button, "hint-inputId");
        hinted |= hint.is_some();
        if kind.eq_ignore_ascii_case("background") {
            background.push(button);
        } else if !kind.eq_ignore_ascii_case("foreground") {
            continue;
        }
        if let Some(id) = hint {
            for input in inputs.iter().filter(|i| i.0 == id) {
                if matched.replace((input, button)).is_some() {
                    return None;
                }
            }
        }
    }
    let ((input, placeholder), button) = match matched {
        Some(pair) => pair,
        None if !hinted && inputs.len() == 1 && background.len() == 1 => (&inputs[0], background[0]),
        _ => return None,
    };
    let arguments = attr(button, "arguments")?;
    if arguments.trim().is_empty() || arguments.contains('\0') {
        return None;
    }
    Some(Reply { input: input.clone(), placeholder: placeholder.clone(), arguments })
}

/// A picture shown beside the words, usually whoever wrote them.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub path: String,
    pub round: bool,
}

/// The picture that stands in for the app's icon, if it is a file on this PC.
pub fn face(xml: &str) -> Option<Face> {
    let mut rest = xml;
    while let Some(i) = rest.find("<image") {
        rest = &rest[i + 6..];
        let tag = &rest[..rest.find('>')?];
        if attr(tag, "placement").is_some_and(|p| p.eq_ignore_ascii_case("appLogoOverride")) {
            let path = file(&attr(tag, "src")?)?;
            return Some(Face { path, round: attr(tag, "hint-crop").is_some_and(|c| c.eq_ignore_ascii_case("circle")) });
        }
    }
    None
}

/// Where a click on it leads, if that is an address anybody can open. Everything else in `launch` is
/// for the program that sent it.
pub fn link(xml: &str) -> Option<String> {
    let rest = &xml[xml.find("<toast")? + 6..];
    let tag = &rest[..end_of_tag(rest)?];
    if !tag.starts_with(char::is_whitespace) || !attr(tag, "activationType")?.eq_ignore_ascii_case("protocol") {
        return None;
    }
    attr(tag, "launch").filter(|l| is_link(l))
}
/// What the program that sent it wants to hear when it is clicked, to open the very chat it is about.
pub fn launch(xml: &str) -> Option<String> {
    let rest = &xml[xml.find("<toast")? + 6..];
    let tag = &rest[..end_of_tag(rest)?];
    if !tag.starts_with(char::is_whitespace) || attr(tag, "activationType").is_some_and(|t| t.eq_ignore_ascii_case("protocol")) {
        return None;
    }
    attr(tag, "launch").filter(|l| !l.trim().is_empty() && !l.contains('\0'))
}
/// `ms-settings:…` or `https://…`, but no file and nothing that starts a program by its path.
fn is_link(s: &str) -> bool {
    let Some((scheme, _)) = s.split_once(':') else { return false };
    // One letter is a drive.
    let named = scheme.len() > 1 && scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    named && !["file", "shell"].iter().any(|n| scheme.eq_ignore_ascii_case(n))
}

fn attr(mut tag: &str, name: &str) -> Option<String> {
    // Skip complete values, including anything that looks like another attribute.
    while tag.starts_with(char::is_whitespace) {
        let (key, v) = tag.trim_start().split_once('=')?;
        let v = v.trim_start();
        let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, after) = v[1..].split_once(q)?;
        if key.trim_end() == name {
            return Some(plain(value));
        }
        tag = after;
    }
    None
}
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').unwrap_or(0);
        let c = match rest.get(1..end).unwrap_or("") {
            "quot" => Some('"'),
            "apos" => Some('\''),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            n => n.strip_prefix('#').and_then(|n| n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())).and_then(char::from_u32),
        };
        // Whatever it is instead stays as it is.
        out.push(c.unwrap_or('&'));
        rest = &rest[if c.is_some() { end + 1 } else { 1 }..];
    }
    out + rest
}
/// `C:\…` or `file:///C:/…`. Whatever would have to be fetched is left alone.
fn file(src: &str) -> Option<String> {
    let p = match src.get(..5) {
        Some(f) if f.eq_ignore_ascii_case("file:") => decode(src[5..].trim_start_matches('/')),
        _ => src.to_string(),
    };
    let p = p.replace('/', "\\");
    let b = p.as_bytes();
    (b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\').then_some(p)
}
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(c)) => {
                out.push(c);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_click_tells_the_program_what_it_was_about() {
        assert_eq!(launch(r#"<toast launch="action=open&amp;chat=7" scenario="reminder"><visual/></toast>"#).as_deref(), Some("action=open&chat=7"));
        assert_eq!(launch(r#"<toast activationType='background' launch='x>y'/>"#).as_deref(), Some("x>y"));
        assert_eq!(launch(r#"<toast activationType="protocol" launch="https://example.com"/>"#), None, "that is a link");
        assert_eq!(launch("<toast><visual><text>launch=\"no\"</text></visual></toast>"), None);
        assert_eq!(launch(r#"<toast launch=" "/>"#), None);
        assert_eq!(launch("<toasted launch=\"no\">"), None);
    }
    #[test]
    fn reply_shapes_with_invented_message_ids() {
        let telegram = r#"<toast><actions><input type="text" id="fast" placeHolderContent="Reply &gt;"/>
            <action content="Send" arguments="action=reply&amp;msg=42" hint-inputId="fast" activationType="background"/>
            <action arguments="read" activationType="background"/></actions></toast>"#;
        assert_eq!(reply(telegram), Some(Reply { input: "fast".into(), placeholder: "Reply >".into(), arguments: "action=reply&msg=42".into() }));
        let whatsapp = "<toast><actions><input id='message' type='text'/><action activationType='background' arguments='reply:123'/><action arguments='open'/></actions></toast>";
        assert_eq!(reply(whatsapp).unwrap().arguments, "reply:123");
        let chrome = r#"<toast><actions><input type='text' id='inline-reply'/>
            <action content="x arguments='other'" hint-inputId='inline-reply' arguments='1|3|a>b' activationType='foreground'/></actions></toast>"#;
        assert_eq!(reply(chrome).unwrap().arguments, "1|3|a>b");
    }
    #[test]
    fn never_guess_a_reply_button() {
        let input = "<input type='text' id='r'/>";
        let button = "<action activationType='background' arguments='x'/>";
        for body in [
            button.to_string(), format!("{input}{button}{button}"), format!("{input}{input}{button}"),
            format!("{input}<action hint-inputId='r' activationType='protocol' arguments='https://example.org'/>"),
            format!("{input}<action hint-inputId='wrong' activationType='background' arguments='send'/>"),
            format!("{input}<action arguments='open'/>"), format!("<!--{input}{button}-->"), format!("<![CDATA[{input}{button}]]>"),
        ] {
            assert_eq!(reply(&format!("<toast><actions>{body}</actions></toast>")), None);
        }
    }
    #[test]
    fn reads_the_words() {
        let xml = &r#"<toast launch="a>b"><visual><binding template="ToastGeneric"><text hint-maxLines="1"> Ola &amp; Jan </text><text/><text></text>
            <image src="x"/><group><subgroup><text id='2' lang="a>b">1 &lt; 2 &#380;&#x142;&nbsp;</text></subgroup></group><text><![CDATA[a & b]]></text><text>c{end}d</text></binding></visual>
            <actions><input id="r" type="text"/><action content="x"/><text>no</text></actions></toast>"#
            .replace("{end}", "\r\n");
        assert_eq!(lines(xml), ["Ola & Jan", "1 < 2 żł&nbsp;", "a & b", "c\nd"]);
        for x in ["", "<text", "<text>", "<text>ą", "<texts>a</texts>", "<text a=\"", "<toast><visual/></toast>", "&", "<text>&</text"] {
            assert!(lines(x).iter().all(|l| l == "&"), "{x}");
        }
    }
    #[test]
    fn finds_who_wrote() {
        let f = |p: &str, round| Some(Face { path: p.into(), round });
        assert_eq!(face(r#"<toast><image placement="hero" src="C:\a.png"/><image placement="appLogoOverride" hint-crop="circle" src="C:\b &amp; c.png"/></toast>"#), f(r"C:\b & c.png", true));
        assert_eq!(face("<image src='file:///C%3A%5CTemp%5Cz%C4%85b.png' placement = 'appLogoOverride'/>"), f(r"C:\Temp\ząb.png", false));
        assert_eq!(face(r#"<image id="1" placement="appLogoOverride" src="C:\Temp/x"/>"#), f(r"C:\Temp\x", false));
    }
    #[test]
    fn finds_where_a_click_leads() {
        let to = |l: &str| Some(l.to_string());
        assert_eq!(link(r#"<toast activationType="protocol" launch="ms-settings:printers"><visual/></toast>"#), to("ms-settings:printers"));
        assert_eq!(link("<?xml version='1.0'?><toast launch='https://example.com/?a=1&amp;b=>' scenario='reminder' activationType = 'Protocol'/>"), to("https://example.com/?a=1&b=>"));
        for x in [
            "",
            "<toast",
            "<toast>",
            "<toasts activationType=\"protocol\" launch=\"a-b:c\"/>",
            // Only the program itself knows what this means.
            r#"<toast launch="ms-settings:printers"/>"#,
            r#"<toast activationType="foreground" launch="ms-settings:printers"/>"#,
            r#"<toast activationType="protocol"/>"#,
            // A button leads somewhere else than the notification.
            r#"<toast><actions><action activationType="protocol" launch="ms-settings:printers"/></actions></toast>"#,
            // Nothing that would start a program or open a file.
            r#"<toast activationType="protocol" launch=""/>"#,
            r#"<toast activationType="protocol" launch="calc.exe"/>"#,
            r#"<toast activationType="protocol" launch="C:\Windows\notepad.exe"/>"#,
            r#"<toast activationType="protocol" launch="\\server\a.exe"/>"#,
            r#"<toast activationType="protocol" launch="File:///C:/Windows/notepad.exe"/>"#,
            r#"<toast activationType="protocol" launch="shell:AppsFolder\x"/>"#,
            r#"<toast activationType="protocol" launch=" ms-settings:printers"/>"#,
            r#"<toast activationType="protocol" launch="1a:b"/>"#,
        ] {
            assert_eq!(link(x), None, "{x}");
        }
    }
    #[test]
    fn unseen_counts_arrivals_and_clears_on_view_click_or_removal() {
        let mut u = Unseen::default();
        // Notifications already present at startup never arrive as new.
        assert!(!u.retain_present(&[1, 2, 3]));
        assert_eq!(u.count(), 0);
        assert!(u.is_empty());

        // Internal messages (id 0) are ignored; duplicate ids are counted once.
        assert!(!u.arrive(0));
        assert!(u.arrive(10));
        assert!(!u.arrive(10));
        assert!(u.arrive(11));
        assert_eq!(u.count(), 2);

        // Clicking or dismissing one message drops only that id.
        assert!(u.remove(10));
        assert!(!u.remove(10));
        assert_eq!(u.count(), 1);

        // Removing the remaining message in Windows clears the count.
        assert!(u.retain_present(&[1, 2, 3]));
        assert_eq!(u.count(), 0);
        assert!(u.is_empty());

        // Multiple arrivals, then opening the notifications tab clears all at once.
        assert!(u.arrive(20));
        assert!(u.arrive(21));
        assert_eq!(u.count(), 2);
        assert!(u.clear());
        assert!(!u.clear());
        assert_eq!(u.count(), 0);

        // Re-arrival of a previously dismissed id counts again.
        assert!(u.arrive(10));
        assert_eq!(u.count(), 1);
        assert!(u.retain_present(&[]));
        assert_eq!(u.count(), 0);
    }

    #[test]
    fn leaves_the_rest_alone() {
        for x in [
            "",
            "<image",
            "<image >",
            r#"<image src="C:\a.png"/>"#,
            r#"<image placement="appLogoOverride" src="https://example.com/a.png"/>"#,
            r#"<image placement="appLogoOverride" src="ms-appx:///a.png"/>"#,
            r#"<image placement="appLogoOverride" src="\\server\a.png"/>"#,
            r#"<image placement="appLogoOverride" xsrc="C:\a.png"/>"#,
            "<image placement=\"appLogoOverride\" src=\"ą",
        ] {
            assert_eq!(face(x), None, "{x}");
        }
    }
}
