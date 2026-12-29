//! Named sets of apps with optional global hotkeys and saved window placements.
use crate::{rect, Rect};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// A keyboard shortcut that launches or arranges an app set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyError {
    /// Needs Ctrl, Alt or Win (or Shift+F1–F12) and a supported key.
    Invalid,
    /// Reserved by Windows (Alt+Tab, Alt+F4, Win+L, Ctrl+Alt+Del, Ctrl+Shift+Esc).
    Reserved,
    /// Already used by Smooth Plus itself.
    Builtin,
    /// Already assigned to another app set.
    Taken(String),
}

impl Hotkey {
    pub const fn new(ctrl: bool, alt: bool, shift: bool, win: bool, vk: u16) -> Self {
        Self { ctrl, alt, shift, win, vk }
    }

    pub fn is_modifier(vk: u16) -> bool {
        matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
    }

    /// Key name for storage and display; `None` if unsupported.
    pub fn key_name(vk: u16) -> Option<String> {
        Some(match vk {
            0x30..=0x39 => ((vk as u8) as char).to_string(),
            0x41..=0x5A => ((vk as u8) as char).to_string(),
            0x70..=0x7B => format!("F{}", vk - 0x6F),
            0x60..=0x69 => format!("Num{}", vk - 0x60),
            0x20 => "Space".into(),
            0x09 => "Tab".into(),
            0x21 => "PgUp".into(),
            0x22 => "PgDn".into(),
            0x23 => "End".into(),
            0x24 => "Home".into(),
            0x25 => "Left".into(),
            0x26 => "Up".into(),
            0x27 => "Right".into(),
            0x28 => "Down".into(),
            0x2D => "Insert".into(),
            0x2E => "Delete".into(),
            0xBA => ";".into(),
            0xBB => "=".into(),
            0xBC => ",".into(),
            0xBD => "-".into(),
            0xBE => ".".into(),
            0xBF => "/".into(),
            0xC0 => "`".into(),
            0xDB => "[".into(),
            0xDC => "\\".into(),
            0xDD => "]".into(),
            0xDE => "'".into(),
            _ => return None,
        })
    }

    fn parse_key(token: &str) -> Option<u16> {
        let up = token.trim().to_ascii_uppercase();
        if up.len() == 1 {
            let b = up.as_bytes()[0];
            if b.is_ascii_digit() || b.is_ascii_uppercase() {
                return Some(b as u16);
            }
        }
        if let Some(rest) = up.strip_prefix('F') {
            if let Ok(n) = rest.parse::<u16>() {
                if (1..=12).contains(&n) {
                    return Some(0x6F + n);
                }
            }
        }
        if let Some(rest) = up.strip_prefix("NUM") {
            if let Ok(n) = rest.parse::<u16>() {
                if n <= 9 {
                    return Some(0x60 + n);
                }
            }
        }
        Some(match up.as_str() {
            "SPACE" => 0x20,
            "TAB" => 0x09,
            "PGUP" | "PAGEUP" => 0x21,
            "PGDN" | "PAGEDOWN" => 0x22,
            "END" => 0x23,
            "HOME" => 0x24,
            "LEFT" => 0x25,
            "UP" => 0x26,
            "RIGHT" => 0x27,
            "DOWN" => 0x28,
            "INS" | "INSERT" => 0x2D,
            "DEL" | "DELETE" => 0x2E,
            ";" => 0xBA,
            "=" => 0xBB,
            "," => 0xBC,
            "-" => 0xBD,
            "." => 0xBE,
            "/" => 0xBF,
            "`" => 0xC0,
            "[" => 0xDB,
            "\\" => 0xDC,
            "]" => 0xDD,
            "'" => 0xDE,
            _ => return None,
        })
    }

    /// Check whether this combination can safely be bound as a global hotkey.
    pub fn validate(self) -> Result<(), HotkeyError> {
        if Self::key_name(self.vk).is_none() || Self::is_modifier(self.vk) {
            return Err(HotkeyError::Invalid);
        }
        let fkey = (0x70..=0x7B).contains(&self.vk);
        if !(self.ctrl || self.alt || self.win || self.shift && fkey) {
            return Err(HotkeyError::Invalid);
        }
        // System-critical combinations.
        if !self.ctrl && self.alt && !self.win && matches!(self.vk, 0x09 | 0x73) // Alt+Tab, Alt+F4
            || self.ctrl && self.alt && !self.win && self.vk == 0x2E // Ctrl+Alt+Del
            || !self.ctrl && !self.alt && !self.shift && self.win && matches!(self.vk, 0x4C | 0x09 | 0x20) // Win+L, Win+Tab, Win+Space
        {
            return Err(HotkeyError::Reserved);
        }
        if self.conflicts_builtin() {
            return Err(HotkeyError::Builtin);
        }
        Ok(())
    }

    /// Smooth Plus's own shortcuts from `keys.rs`.
    pub fn conflicts_builtin(self) -> bool {
        if self.win && self.alt && !self.ctrl && !self.shift && self.vk == 0x4E {
            return true; // Win+Alt+N
        }
        if self.win && !self.alt {
            if self.ctrl && !self.shift && self.vk == 0x56 {
                return true; // Win+Ctrl+V
            }
            if !self.ctrl {
                if (0x31..=0x39).contains(&self.vk) {
                    return true; // Win+1..9, Win+Shift+1..9
                }
                if !self.shift && matches!(self.vk, 0x41 | 0x42 | 0x4E | 0x51 | 0x53 | 0x56) {
                    return true; // Win+A/B/N/Q/S/V
                }
            }
        }
        false
    }

    pub fn parse(s: &str) -> Option<Self> {
        let mut hk = Hotkey::default();
        let mut saw_key = false;
        for raw in s.split('+') {
            let part = raw.trim();
            if part.is_empty() {
                continue;
            }
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => hk.ctrl = true,
                "alt" => hk.alt = true,
                "shift" => hk.shift = true,
                "win" | "super" | "meta" => hk.win = true,
                _ => {
                    if saw_key {
                        return None;
                    }
                    hk.vk = Self::parse_key(part)?;
                    saw_key = true;
                }
            }
        }
        (saw_key && hk.validate().is_ok()).then_some(hk)
    }

    /// Compact canonical form for `config.toml`, e.g. `Ctrl+Alt+1`.
    pub fn canonical(self) -> String {
        self.join("+")
    }

    /// Spaced display form matching the rest of the settings UI, e.g. `Ctrl + Alt + 1`.
    pub fn label(self) -> String {
        self.join(" + ")
    }

    fn join(self, sep: &str) -> String {
        let mut parts: Vec<String> = Vec::with_capacity(5);
        if self.ctrl {
            parts.push("Ctrl".into());
        }
        if self.win {
            parts.push("Win".into());
        }
        if self.alt {
            parts.push("Alt".into());
        }
        if self.shift {
            parts.push("Shift".into());
        }
        if let Some(k) = Self::key_name(self.vk) {
            parts.push(k);
        }
        parts.join(sep)
    }

    pub fn matches(self, ctrl: bool, alt: bool, shift: bool, win: bool, vk: u16) -> bool {
        self.vk == vk && self.ctrl == ctrl && self.alt == alt && self.shift == shift && self.win == win
    }
}

/// How a window in a set is positioned on its monitor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Snap {
    /// Leave placement up to the program.
    #[default]
    Auto,
    /// Maximised on the chosen monitor.
    Full,
    /// Left half of the work area.
    Left,
    /// Right half of the work area.
    Right,
    /// Top-left quarter.
    TopLeft,
    /// Top-right quarter.
    TopRight,
    /// Bottom-left quarter.
    BottomLeft,
    /// Bottom-right quarter.
    BottomRight,
    /// Exact fractional bounds captured from an open window.
    Custom,
}

/// Target monitor and placement inside that monitor's work area.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    /// Stable monitor key (`Monitor::key`); empty means the main screen.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub screen: String,
    /// Last friendly monitor name, kept recognisable if disconnected.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub screen_name: String,
    #[serde(default)]
    pub snap: Snap,
    /// Fractional `[x, y, w, h]` inside the monitor's `rcWork`, used when `snap == Snap::Custom`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_: Option<[f32; 4]>,
}

impl Place {
    /// Target fractional rect and whether the window should be maximised.
    /// `None` means `Snap::Auto` (do not move).
    pub fn resolved(&self) -> Option<([f32; 4], bool)> {
        match self.snap {
            Snap::Auto => None,
            Snap::Full => Some(([0.0, 0.0, 1.0, 1.0], true)),
            Snap::Left => Some(([0.0, 0.0, 0.5, 1.0], false)),
            Snap::Right => Some(([0.5, 0.0, 0.5, 1.0], false)),
            Snap::TopLeft => Some(([0.0, 0.0, 0.5, 0.5], false)),
            Snap::TopRight => Some(([0.5, 0.0, 0.5, 0.5], false)),
            Snap::BottomLeft => Some(([0.0, 0.5, 0.5, 0.5], false)),
            Snap::BottomRight => Some(([0.5, 0.5, 0.5, 0.5], false)),
            Snap::Custom => self.box_.map(|b| (clamp_box(b), false)),
        }
    }

    pub fn repair(&mut self) {
        self.screen = self.screen.trim().to_owned();
        self.screen_name = self.screen_name.trim().to_owned();
        self.box_ = self.box_.map(clamp_box);
        if self.snap == Snap::Custom && self.box_.is_none() {
            self.snap = Snap::Auto;
        }
    }
}

/// Clamp a fractional `[x, y, w, h]` box so windows always stay visible and reasonably sized.
pub fn clamp_box(b: [f32; 4]) -> [f32; 4] {
    let finite = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };
    let w = finite(b[2], 0.5).clamp(0.15, 1.0);
    let h = finite(b[3], 0.5).clamp(0.15, 1.0);
    let x = finite(b[0], 0.0).clamp(0.0, (1.0 - w).max(0.0));
    let y = finite(b[1], 0.0).clamp(0.0, (1.0 - h).max(0.0));
    [round4(x), round4(y), round4(w), round4(h)]
}

fn round4(v: f32) -> f32 {
    (v * 10_000.0).round() / 10_000.0
}

/// Convert a fractional box inside a monitor's work area into concrete desktop coordinates.
/// Automatically respects reserved space on any of the four screen edges.
pub fn to_work_rect(work: Rect, frac: [f32; 4]) -> Rect {
    let [fx, fy, fw, fh] = clamp_box(frac);
    let ww = work.w.max(1.0);
    let wh = work.h.max(1.0);
    let x = (work.x + ww * fx).round();
    let y = (work.y + wh * fy).round();
    let r = (work.x + ww * (fx + fw)).round().min(work.right().round());
    let b = (work.y + wh * (fy + fh)).round().min(work.bottom().round());
    let w = (r - x).max(200.0f32.min(ww));
    let h = (b - y).max(120.0f32.min(wh));
    let x = x.min((work.right().round() - w).max(work.x.round()));
    let y = y.min((work.bottom().round() - h).max(work.y.round()));
    rect(x, y, w, h)
}

/// Convert an observed window rect on a monitor's work area into a `Snap` and optional custom box.
pub fn from_work_rect(work: Rect, seen: Rect, maximized: bool) -> (Snap, Option<[f32; 4]>) {
    if maximized {
        return (Snap::Full, None);
    }
    let ww = work.w.max(1.0);
    let wh = work.h.max(1.0);
    let b = clamp_box([(seen.x - work.x) / ww, (seen.y - work.y) / wh, seen.w / ww, seen.h / wh]);
    (Snap::Custom, Some(b))
}

/// One program inside an app set.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SetApp {
    pub id: String,
    #[serde(default)]
    pub place: Place,
}

/// A named set of programs with an optional global hotkey.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSet {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hotkey: String,
    #[serde(default)]
    pub apps: Vec<SetApp>,
}

impl AppSet {
    pub fn hotkey(&self) -> Option<Hotkey> {
        Hotkey::parse(&self.hotkey)
    }

    pub fn repair(&mut self) {
        self.hotkey = Hotkey::parse(&self.hotkey).map_or_else(String::new, Hotkey::canonical);
        let mut seen = HashSet::new();
        self.apps.retain_mut(|a| {
            a.id = a.id.trim().to_owned();
            a.place.repair();
            !a.id.is_empty() && seen.insert(a.id.to_lowercase())
        });
    }
}

/// What launching a set needs to do right now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Already open windows that should be restored/moved without launching a second instance.
    pub move_now: Vec<(isize, String, Place)>,
    /// Apps not currently open and not already starting: launch these and place their windows once open.
    pub start: Vec<(String, Place)>,
    /// Apps that were already launched recently and are still starting up.
    pub pending: Vec<String>,
}

/// Decide which apps in a set are already open (move only, never re-launch) and which need launching.
/// `open` is `(hwnd, owner_app_id)` front to back.
pub fn plan_launch(apps: &[SetApp], open: &[(isize, String)], starting: &[String]) -> Plan {
    let mut plan = Plan::default();
    let mut claimed: HashSet<isize> = HashSet::new();
    for entry in apps {
        if entry.id.is_empty() {
            continue;
        }
        let existing = open
            .iter()
            .find(|(h, owner)| !claimed.contains(h) && owner.eq_ignore_ascii_case(&entry.id));
        if let Some((hwnd, _)) = existing {
            claimed.insert(*hwnd);
            plan.move_now.push((*hwnd, entry.id.clone(), entry.place.clone()));
        } else if starting.iter().any(|s| s.eq_ignore_ascii_case(&entry.id)) {
            plan.pending.push(entry.id.clone());
        } else {
            plan.start.push((entry.id.clone(), entry.place.clone()));
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys_parse_format_and_reject_unsafe_combos() {
        let hk = Hotkey::parse("ctrl + alt + 1").unwrap();
        assert_eq!(hk, Hotkey::new(true, true, false, false, 0x31));
        assert_eq!(hk.canonical(), "Ctrl+Alt+1");
        assert_eq!(hk.label(), "Ctrl + Alt + 1");
        assert_eq!(Hotkey::parse(&hk.label()), Some(hk));
        assert!(hk.matches(true, true, false, false, 0x31));
        assert!(!hk.matches(true, false, false, false, 0x31));

        let f = Hotkey::parse("Shift+F5").unwrap();
        assert_eq!(f.canonical(), "Shift+F5");
        let w = Hotkey::parse("Win+Alt+G").unwrap();
        assert_eq!(w.canonical(), "Win+Alt+G");

        // Unsafe, built-in, or bare keys are rejected.
        for bad in [
            "",
            "A",
            "Shift+A",
            "Ctrl+Alt+Delete",
            "Alt+Tab",
            "Alt+F4",
            "Win+L",
            "Win+1",
            "Win+Shift+3",
            "Win+A",
            "Win+V",
            "Win+Ctrl+V",
            "Ctrl+Alt",
            "Ctrl+A+B",
        ] {
            assert_eq!(Hotkey::parse(bad), None, "{bad}");
        }
        assert_eq!(Hotkey::new(false, true, false, false, 0x09).validate(), Err(HotkeyError::Reserved));
        assert_eq!(Hotkey::new(false, false, false, true, 0x31).validate(), Err(HotkeyError::Builtin));
        assert_eq!(Hotkey::new(false, false, true, false, 0x41).validate(), Err(HotkeyError::Invalid));
    }

    #[test]
    fn work_rect_respects_all_four_edges_and_negative_monitors() {
        // Left-side monitor with negative x, bar reserving 60px on the left edge.
        let left_bar = rect(-1920.0 + 60.0, 0.0, 1860.0, 1080.0);
        let l = to_work_rect(left_bar, [0.0, 0.0, 0.5, 1.0]);
        let r = to_work_rect(left_bar, [0.5, 0.0, 0.5, 1.0]);
        assert_eq!(l, rect(-1860.0, 0.0, 930.0, 1080.0));
        assert_eq!(r, rect(-930.0, 0.0, 930.0, 1080.0));
        assert_eq!(l.right(), r.x, "halves touch with no gap");

        // Top, bottom, right bar reservations.
        for work in [
            rect(0.0, 56.0, 1920.0, 1024.0),   // Top bar
            rect(0.0, 0.0, 1920.0, 1024.0),    // Bottom bar
            rect(0.0, 0.0, 1864.0, 1080.0),    // Right bar
            rect(56.0, 0.0, 1864.0, 1080.0),   // Left bar
        ] {
            let orig = rect(work.x + 120.0, work.y + 80.0, 820.0, 610.0);
            let (snap, b) = from_work_rect(work, orig, false);
            assert_eq!(snap, Snap::Custom);
            let back = to_work_rect(work, b.unwrap());
            assert!((back.x - orig.x).abs() <= 1.0 && (back.y - orig.y).abs() <= 1.0);
            assert!((back.w - orig.w).abs() <= 1.0 && (back.h - orig.h).abs() <= 1.0);
        }

        // Clamps broken/NaN inputs safely inside work area.
        let safe = clamp_box([f32::NAN, -5.0, 0.01, 9.0]);
        assert_eq!(safe, [0.0, 0.0, 0.15, 1.0]);
    }

    #[test]
    fn plan_launch_never_relaunches_already_open_or_starting_apps() {
        let app = |id: &str, snap| SetApp { id: id.into(), place: Place { snap, ..Default::default() } };
        let set = vec![
            app("MSEdge", Snap::Left),
            app("Discord", Snap::Right),
            app("Steam", Snap::Full),
            app("Spotify", Snap::Auto),
        ];
        let open = vec![(101, "msedge".into()), (102, "Notepad".into()), (103, "Spotify".into())];
        let starting = vec!["steam".into()];
        let plan = plan_launch(&set, &open, &starting);

        assert_eq!(plan.move_now.len(), 2);
        assert_eq!((plan.move_now[0].0, plan.move_now[0].1.as_str(), plan.move_now[0].2.snap), (101, "MSEdge", Snap::Left));
        assert_eq!((plan.move_now[1].0, plan.move_now[1].1.as_str(), plan.move_now[1].2.snap), (103, "Spotify", Snap::Auto));
        assert_eq!(plan.start.len(), 1);
        assert_eq!((plan.start[0].0.as_str(), plan.start[0].1.snap), ("Discord", Snap::Right));
        assert_eq!(plan.pending, vec!["Steam".to_string()]);
    }
}
