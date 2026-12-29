//! One message-mode pipe write per frame. Never serialize Rust layout.
use crate::keys::Key;
use smooth_core::sets::Hotkey;

pub const MAX: usize = 4096;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub enabled: bool,
    pub win: bool,
    pub alt_tab: bool,
    pub volume: bool,
    pub clips: bool,
    pub recording: bool,
    pub hotkeys: Vec<Hotkey>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Frame {
    State(State),
    SwitchEnd(u64),
    Front(u32, isize),
    LetForward,
    Hello(u32),
    Ready,
    Key(Key, u64),
    Snip,
    Fronted(u32, bool),
}

fn flags(bits: &[bool]) -> u8 {
    bits.iter().enumerate().fold(0, |v, (i, b)| v | ((*b as u8) << i))
}

fn chord(h: Hotkey) -> [u8; 2] {
    [flags(&[h.ctrl, h.alt, h.shift, h.win]), h.vk as u8]
}

fn hotkey(f: u8, v: u8) -> Option<Hotkey> {
    (f < 16 && (1..255).contains(&v) && !Hotkey::is_modifier(v as u16))
        .then(|| Hotkey::new(f & 1 != 0, f & 2 != 0, f & 4 != 0, f & 8 != 0, v as u16))
}

fn key_bytes(key: Key) -> Vec<u8> {
    use Key::*;
    vec![match key {
        Win => 0, Start => 1, Quick => 2, Tray => 3, Search => 4, Notes => 5, Sound => 6, Clips => 7, NewNote => 18,
        SwitchDone => 8, VolumeUp => 9, VolumeDown => 10, Mute => 11, Language => 12,
        App(n, new) => return vec![13, n as u8, new as u8],
        Switch(back) => return vec![14, back as u8],
        SwitchKey(k) => return vec![15, k as u8],
        Hotkey(h) | Record(h) => {
            let [f, v] = chord(h);
            return vec![if matches!(key, Record(_)) { 17 } else { 16 }, f, v];
        }
    }]
}

fn key(data: &[u8]) -> Option<Key> {
    use Key::*;
    Some(match *data {
        [0] => Win, [1] => Start, [2] => Quick, [3] => Tray, [4] => Search, [5] => Notes, [6] => Sound, [7] => Clips, [18] => NewNote,
        [8] => SwitchDone, [9] => VolumeUp, [10] => VolumeDown, [11] => Mute, [12] => Language,
        [13, n, b] if n < 9 && b < 2 => App(n as usize, b != 0),
        [14, b] if b < 2 => Switch(b != 0),
        [15, v] if (1..255).contains(&v) => SwitchKey(v as u16),
        [16, f, v] => { let h = hotkey(f, v)?; h.validate().ok()?; Hotkey(h) },
        [17, f, v] if f & 8 != 0 && v != 27 => Record(hotkey(f, v)?),
        _ => return None,
    })
}

impl Frame {
    pub fn encode(&self) -> Vec<u8> {
        let mut b = Vec::new();
        match self {
            Self::State(s) => {
                b.extend([1, flags(&[s.enabled, s.win, s.alt_tab, s.volume, s.clips, s.recording]), s.hotkeys.len() as u8]);
                for h in &s.hotkeys { b.extend(chord(*h)); }
            }
            Self::SwitchEnd(g) => { b.push(2); b.extend(g.to_le_bytes()); }
            Self::Front(id, h) => { b.push(3); b.extend(id.to_le_bytes()); b.extend((*h as i64).to_le_bytes()); }
            Self::LetForward => b.push(4),
            Self::Hello(v) => { b.push(5); b.extend(v.to_le_bytes()); }
            Self::Ready => b.push(6),
            Self::Key(k, g) => { b.push(7); b.extend(g.to_le_bytes()); b.extend(key_bytes(*k)); }
            Self::Snip => b.push(8),
            Self::Fronted(id, ok) => { b.push(9); b.extend(id.to_le_bytes()); b.push(*ok as u8); }
        }
        b
    }

    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() > MAX { return None; }
        let (&tag, b) = data.split_first()?;
        let id = || Some(u32::from_le_bytes(b.get(..4)?.try_into().ok()?));
        Some(match tag {
            1 if b.len() >= 2 && b[0] < 64 && b[1] <= 64 && b.len() == 2 + b[1] as usize * 2 => {
                let mut hotkeys = Vec::new();
                for pair in b[2..].chunks_exact(2) {
                    let h = hotkey(pair[0], pair[1])?;
                    h.validate().ok()?;
                    hotkeys.push(h);
                }
                let f = b[0];
                Self::State(State { enabled: f & 1 != 0, win: f & 2 != 0, alt_tab: f & 4 != 0, volume: f & 8 != 0, clips: f & 16 != 0, recording: f & 32 != 0, hotkeys })
            }
            2 => Self::SwitchEnd(u64::from_le_bytes(b.try_into().ok()?)),
            3 if b.len() == 12 => Self::Front(id()?, i64::from_le_bytes(b[4..].try_into().ok()?).try_into().ok()?),
            4 if b.is_empty() => Self::LetForward,
            5 if b.len() == 4 => Self::Hello(id()?),
            6 if b.is_empty() => Self::Ready,
            7 if b.len() > 8 => Self::Key(key(&b[8..])?, u64::from_le_bytes(b[..8].try_into().ok()?)),
            8 if b.is_empty() => Self::Snip,
            9 if b.len() == 5 && b[4] < 2 => Self::Fronted(id()?, b[4] != 0),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_frames() {
        let h = Hotkey::parse("Win+Alt+G").unwrap();
        let mut all = vec![Frame::State(State { enabled: true, win: true, recording: true, hotkeys: vec![h; 64], ..State::default() }),
            Frame::SwitchEnd(7), Frame::Front(5, -12), Frame::LetForward, Frame::Hello(1), Frame::Ready, Frame::Snip, Frame::Fronted(35, true)];
        for k in [Key::Win, Key::Start, Key::Quick, Key::Tray, Key::Search, Key::Notes, Key::Sound, Key::Clips, Key::NewNote, Key::SwitchDone, Key::VolumeUp, Key::VolumeDown, Key::Mute, Key::Language, Key::App(8, true), Key::Switch(false), Key::SwitchKey(46), Key::Hotkey(h), Key::Record(h)] {
            all.push(Frame::Key(k, 12));
        }
        for f in all {
            let mut b = f.encode();
            assert_eq!(Frame::decode(&b), Some(f));
            for i in 0..b.len() { assert_eq!(Frame::decode(&b[..i]), None); }
            b.push(0);
            assert_eq!(Frame::decode(&b), None);
        }
        for b in [vec![1, 64, 0], vec![1, 1, 1, 0, 65], vec![9, 1, 0, 0, 0, 2], vec![0; MAX + 1], Frame::State(State { hotkeys: vec![h; 65], ..State::default() }).encode()] {
            assert_eq!(Frame::decode(&b), None);
        }
    }
}
