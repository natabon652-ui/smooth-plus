//! Everything that makes the bar what it is, in one file that can be kept anywhere and loaded again.
//!
//! It is the file of the settings with one more section. So an old `config.toml` can be loaded as well, and somebody
//! who opens it can read it. What was copied is not in it: there may be passwords among that.
use crate::config::Config;
use crate::notes::Notes;
use crate::store::{OwnEvent, ScreenTime, Todo};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What there is besides the settings.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct More {
    /// The day it was saved on.
    pub made: String,
    pub todos: Vec<Todo>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "write_notes")]
    pub notes: Option<Notes>,
    pub events: Vec<OwnEvent>,
    pub screen: ScreenTime,
    /// The pictures chosen for apps, which would be missing on another computer.
    pub pictures: BTreeMap<String, Image>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Image {
    /// The name of the file.
    pub name: String,
    data: String,
}
impl Image {
    pub fn new(name: &str, bytes: &[u8]) -> Image {
        Image { name: name.into(), data: bytes.iter().map(|b| format!("{b:02x}")).collect() }
    }
    pub fn bytes(&self) -> Option<Vec<u8>> {
        let d = self.data.as_bytes();
        let digit = |c: u8| (c as char).to_digit(16).map(|v| v as u8);
        (!d.is_empty() && d.len().is_multiple_of(2)).then(|| d.chunks_exact(2).map(|c| Some(digit(c[0])? << 4 | digit(c[1])?)).collect())?
    }
}

const PART: &str = "backup";

// Future JSON fields can contain null or integers outside TOML's signed range.
// In that case keep the entire part as JSON instead of losing fields or failing the backup.
fn write_notes<S: serde::Serializer>(part: &Option<Notes>, serializer: S) -> Result<S::Ok, S::Error> {
    let Some(notes) = part else { return serializer.serialize_none() };
    if let Ok(value) = toml::Value::try_from(notes) {
        if value.clone().try_into::<Notes>().as_ref().ok() == Some(notes) {
            return value.serialize(serializer);
        }
    }
    serializer.serialize_str(&serde_json::to_string(notes).map_err(serde::ser::Error::custom)?)
}

pub fn write(cfg: &Config, more: &More) -> Option<String> {
    let mut t = toml::Table::try_from(cfg).ok()?;
    t.insert(PART.into(), toml::Value::try_from(more).ok()?);
    Some(format!("# {}\n\n{}", crate::NAME, toml::to_string_pretty(&t).ok()?))
}

/// `None` for something else than such a file: then nothing must change.
pub fn read(text: &str) -> Option<(Config, More)> {
    let t = text.trim_start_matches('\u{feff}').parse::<toml::Table>().ok()?;
    if !["general", "look", "bar"].iter().all(|k| t.get(*k).is_some_and(|v| v.is_table())) {
        return None;
    }
    let cfg = Config::parse(&toml::to_string(&t).ok()?);
    // Each part on its own: one that makes no sense does not take the others with it.
    fn part<T: Default + for<'a> Deserialize<'a>>(t: &toml::Table, k: &str) -> T {
        t.get(PART).and_then(|m| m.get(k)).and_then(|v| v.clone().try_into().ok()).unwrap_or_default()
    }
    let notes = match t.get(PART).and_then(|m| m.get("notes")) {
        Some(toml::Value::String(json)) => serde_json::from_str(json).ok(),
        _ => part(&t, "notes"),
    };
    let more = More { made: part(&t, "made"), todos: part(&t, "todos"), notes, events: part(&t, "events"), screen: part(&t, "screen"), pictures: part(&t, "pictures") };
    Some((cfg, more))
}

impl More {
    /// What is not there yet comes back. Nothing that has been added since is lost.
    pub fn join(self, todos: &mut Vec<Todo>, events: &mut Vec<OwnEvent>, screen: &mut ScreenTime, notes: &mut Notes) {
        if let Some(other) = self.notes {
            notes.join(other);
        }
        for t in self.todos {
            // Ticked off or not, it is the same.
            if !todos.iter().any(|x| x.text == t.text && x.day == t.day) {
                todos.push(t);
            }
        }
        for e in self.events {
            if !events.contains(&e) {
                events.push(e);
            }
        }
        for (day, apps) in self.screen.days {
            let own = screen.days.entry(day).or_default();
            for (app, secs) in apps {
                let v = own.entry(app).or_default();
                *v = secs.max(*v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Edge, Island};
    use crate::date::Date;
    use crate::design::Design;

    fn all() -> (Config, More) {
        let mut c = Config::default();
        (c.bar.edge, c.look.design, c.look.tint) = (Edge::Left, Design::Aurora, 0.5);
        c.bar.order.reverse();
        c.bar.hidden = vec![Island::Disk];
        c.bar.pins = Some(vec!["Папка с пробелом".into(), r"C:\a b\с.exe".into()]);
        c.bar.start_pins = Some(vec!["folder:Игры|a|b".into(), "one".into()]);
        c.bar.icons.insert("app".into(), r"C:\x.png".into());
        c.general.name = "= \"кавычки\"\n".into();
        let mut screen = ScreenTime::default();
        screen.add(Date::new(2026, 12, 27), "app", 90);
        let more = More {
            made: "2026-12-27".into(),
            notes: Some(Notes::default()),
            todos: vec![Todo { text: "Купить хлеб".into(), done: true, day: Date::new(2026, 12, 27) }],
            events: vec![OwnEvent { all_day: None, title: "Обед".into(), start: 1_800_000_000 }],
            screen,
            pictures: BTreeMap::from([("app".to_string(), Image::new("x.png", &[0, 7, 255, 128]))]),
        };
        (c, more)
    }

    #[test]
    fn all_of_it_comes_back() {
        let (c, more) = all();
        let (c2, m2) = read(&write(&c, &more).unwrap()).unwrap();
        assert_eq!(c2, c);
        assert_eq!((&m2.made, &m2.todos, &m2.events, &m2.screen.days, &m2.pictures), (&more.made, &more.todos, &more.events, &more.screen.days, &more.pictures));
        assert_eq!(m2.pictures["app"].bytes().unwrap(), [0, 7, 255, 128]);
        // A default one as well, and with the mark some editors put in front.
        let plain = write(&Config::default(), &More::default()).unwrap();
        assert_eq!(read(&format!("\u{feff}{plain}")).unwrap().0, Config::default());
    }
    #[test]
    fn the_file_of_the_settings_itself_can_be_loaded() {
        let (c, _) = all();
        let (c2, more) = read(&toml::to_string_pretty(&c).unwrap()).unwrap();
        assert!(c2 == c && more.todos.is_empty() && more.pictures.is_empty());
    }
    #[test]
    fn anything_else_changes_nothing() {
        for bad in ["", "hello", "{\"general\": 1}", "[package]\nname = \"x\"", "[general]\nname = \"x\"", "general = 1\nlook = 2\nbar = 3", "\0\u{1}\u{2}"] {
            assert!(read(bad).is_none(), "{bad:?}");
        }
        // Cut off in the middle.
        let (c, more) = all();
        let text = write(&c, &more).unwrap();
        assert!(read(&text[..text.find("[look]").unwrap() + 3]).is_none());
        // One broken part does not take the others along.
        let odd = format!("{}\n[backup]\nmade = 5\ntodos = \"x\"\nevents = [{{ title = \"a\", start = 5 }}]\n", toml::to_string(&c).unwrap());
        let (c2, m) = read(&odd).unwrap();
        assert!(c2 == c && m.made.is_empty() && m.todos.is_empty() && m.events.len() == 1);
        assert!(Image { name: "a".into(), data: "0g".into() }.bytes().is_none() && Image { name: "a".into(), data: "0ff".into() }.bytes().is_none());
    }
    #[test]
    fn nothing_that_came_later_is_lost() {
        let (_, more) = all();
        let day = Date::new(2026, 12, 27);
        let new = Todo { text: "Новое".into(), done: false, day };
        let mut todos = vec![Todo { done: false, ..more.todos[0].clone() }, new.clone()];
        let (mut events, mut screen) = (vec![], ScreenTime::default());
        screen.add(day, "app", 200);
        screen.add(day, "other", 5);
        for _ in 0..2 {
            more.clone().join(&mut todos, &mut events, &mut screen, &mut Notes::default());
        }
        assert_eq!((todos.len(), &todos[1], todos[0].done, events.len()), (2, &new, false, 1));
        assert_eq!(screen.total(day), 205);
    }
}
