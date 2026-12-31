//! Battery readings for connected peripherals (gamepads, mice, headphones, other devices):
//! device classification, merging across Windows API sources, and low-battery notice hysteresis.
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Gamepad,
    Mouse,
    Keyboard,
    Headphones,
    #[default]
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Exact percentage 0..=100 (Bluetooth, Windows.Gaming.Input, Windows.Devices.Power).
    Percent(u8),
    /// Coarse levels reported by XInput, which only distinguishes empty / low / medium / full.
    Empty,
    Low,
    Medium,
    Full,
}

impl Level {
    /// At or below 15 % (or XInput empty / low).
    pub fn is_low(self) -> bool {
        match self {
            Level::Percent(p) => p <= 15,
            Level::Empty | Level::Low => true,
            Level::Medium | Level::Full => false,
        }
    }
    /// Above 25 % (or XInput medium / full), which rearms the low-battery notice.
    pub fn is_recovered(self) -> bool {
        match self {
            Level::Percent(p) => p > 25,
            Level::Medium | Level::Full => true,
            Level::Empty | Level::Low => false,
        }
    }
    pub fn is_exact(self) -> bool {
        matches!(self, Level::Percent(_))
    }
    /// Numeric ordering key (lower means less charge left).
    pub fn rank(self) -> u8 {
        match self {
            Level::Percent(p) => p.min(100),
            Level::Empty => 0,
            Level::Low => 15,
            Level::Medium => 55,
            Level::Full => 100,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Bluetooth,
    Gaming,
    XInput,
    Power,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Stable key across polls and sources for deduplication and notice tracking.
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub level: Level,
    pub charging: bool,
    pub source: Source,
}

/// Normalise a device name for matching across sources, stripping driver/profile suffixes.
pub fn norm_name(name: &str) -> String {
    let mut tokens: Vec<String> = name
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .collect();
    loop {
        let drop_last = match tokens.last().map(String::as_str) {
            Some("battery" | "stereo" | "audio" | "le" | "ble" | "free") => true,
            _ => false,
        };
        if drop_last && tokens.len() > 1 {
            let popped = tokens.pop();
            if popped.as_deref() == Some("free") && tokens.last().map(String::as_str) == Some("hands") && tokens.len() > 1 {
                tokens.pop();
            }
        } else {
            break;
        }
    }
    tokens.join(" ")
}

/// Stable identifier derived from a device name when no hardware id is available.
pub fn canonical_id(name: &str) -> String {
    let n = norm_name(name);
    if n.is_empty() { name.trim().to_lowercase() } else { n }
}

/// Compact display name for the one-line quick settings strip.
pub fn short_name(name: &str) -> String {
    let raw = name.trim();
    if raw.is_empty() {
        return String::new();
    }
    // Strip common parenthetical suffixes like "(Xbox One For Windows)" or "(Bluetooth)".
    let base = match raw.split_once('(') {
        Some((head, _)) if !head.trim().is_empty() => head.trim(),
        _ => raw,
    };
    let words: Vec<&str> = base.split_whitespace().collect();
    let mut kept: Vec<&str> = words
        .iter()
        .copied()
        .filter(|w| !matches!(w.to_ascii_lowercase().as_str(), "wireless" | "bluetooth" | "stereo" | "hands-free" | "battery"))
        .collect();
    // When a brand/model word remains and the glyph already conveys the device kind,
    // trim a trailing generic noun like "Controller" or "Headset" (keep "Pro Controller").
    if kept.len() >= 2 {
        let last = kept.last().unwrap().to_ascii_lowercase();
        let prev = kept[kept.len() - 2].to_ascii_lowercase();
        if matches!(last.as_str(), "controller" | "gamepad" | "headset" | "headphones" | "mouse") && prev != "pro" {
            kept.pop();
        }
    }
    if kept.is_empty() {
        base.to_owned()
    } else {
        kept.join(" ")
    }
}

/// Classify a peripheral into Gamepad / Mouse / Headphones / Other from its Windows AEP
/// category (if known) and its friendly name.
pub fn classify(name: &str, category: &str) -> Kind {
    let cat = category.to_lowercase();
    if !cat.is_empty() {
        if contains_any(&cat, &["gaming", "gamecontroller", "gamepad", "joystick"]) {
            return Kind::Gamepad;
        }
        if contains_any(&cat, &["mouse", "trackball", "pointing"]) {
            return Kind::Mouse;
        }
        if contains_any(&cat, &["keyboard", "keypad"]) {
            return Kind::Keyboard;
        }
        if contains_any(&cat, &["headphone", "headset", "earbud", "earphone", "handsfree"]) {
            return Kind::Headphones;
        }
    }
    let n = name.to_lowercase();
    // Check headphones/headsets before generic brand words like "xbox" so "Xbox Wireless Headset" is Headphones.
    if contains_any(
        &n,
        &[
            "headphone", "headset", "earbud", "earphone", "airpods", "buds", "wh-1000", "wf-1000",
            "quietcomfort", "qc35", "qc45", "arctis", "barracuda", "blackshark", "kraken", "virtuoso",
            "hs80", "pulse 3d", "наушник", "гарнитур",
        ],
    ) {
        return Kind::Headphones;
    }
    if contains_any(
        &n,
        &[
            "gamepad", "controller", "xbox", "dualsense", "dualshock", "joy-con", "joycon",
            "8bitdo", "геймпад", "контроллер", "джойстик",
        ],
    ) {
        return Kind::Gamepad;
    }
    if contains_any(
        &n,
        &[
            "mouse", "trackball", "mx master", "mx anywhere", "mx vertical", "superlight",
            "deathadder", "basilisk", "viper", "orochi", "aerox", "мышь", "мышка",
        ],
    ) {
        return Kind::Mouse;
    }
    if contains_any(&n, &["keyboard", "keypad", "клавиатур"]) {
        return Kind::Keyboard;
    }
    Kind::Other
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|k| haystack.contains(k))
}

/// Whether a `Windows.Devices.Power.Battery` device interface id belongs to an external
/// peripheral rather than the computer's own built-in ACPI battery.
pub fn is_peripheral_battery_id(device_id: &str) -> bool {
    let u = device_id.to_ascii_uppercase();
    if u.contains("ACPI#") || u.contains("PNP0C0A") || u.contains("ROOT#") || u.contains("COMPOSITE") {
        return false;
    }
    u.contains("HID#") || u.contains("USB#") || u.contains("BTH")
}

/// Whether a Bluetooth/Gaming gamepad is likely an Xbox/XInput device that would also show up in XInput.
fn xinput_compatible(d: &Device) -> bool {
    if d.kind != Kind::Gamepad {
        return false;
    }
    let n = d.name.to_lowercase();
    if contains_any(&n, &["dualsense", "dualshock", "playstation", "ps4", "ps5", "switch", "joy-con", "joycon", "nintendo"]) {
        return false;
    }
    d.source == Source::Gaming || contains_any(&n, &["xbox", "xinput", "controller", "gamepad"])
}

fn is_generic_name(name: &str) -> bool {
    let n = norm_name(name);
    n.is_empty()
        || n == "gamepad"
        || n == "xbox controller"
        || n.starts_with("xbox controller ")
        || n.starts_with("controller xbox")
}

fn same_device(a: &Device, b: &Device) -> bool {
    if !a.id.is_empty() && !b.id.is_empty() && a.id.eq_ignore_ascii_case(&b.id) {
        return true;
    }
    let na = norm_name(&a.name);
    let nb = norm_name(&b.name);
    if na.is_empty() || nb.is_empty() {
        return false;
    }
    if na == nb {
        return true;
    }
    let compatible_kind = a.kind == b.kind || a.kind == Kind::Other || b.kind == Kind::Other;
    if compatible_kind {
        let (short, long) = if na.len() <= nb.len() { (&na, &nb) } else { (&nb, &na) };
        if short.len() >= 4 && long.starts_with(short.as_str()) && long.as_bytes().get(short.len()) == Some(&b' ') {
            return true;
        }
    }
    false
}

fn combine(into: &mut Device, other: Device) {
    // Prefer a specific kind over Other.
    if into.kind == Kind::Other && other.kind != Kind::Other {
        into.kind = other.kind;
    }
    // Preserve charging if either source reports it.
    into.charging |= other.charging;
    // Prefer exact percentage over coarse XInput level; between two exact readings keep the fresher/richer source.
    let take_level = match (into.level.is_exact(), other.level.is_exact()) {
        (false, true) => true,
        (true, false) => false,
        _ => matches!(other.source, Source::Gaming | Source::Power) && into.source == Source::Bluetooth,
    };
    if take_level {
        into.level = other.level;
    }
    // Prefer a specific friendly name over a generic fallback name.
    if is_generic_name(&into.name) && !is_generic_name(&other.name) {
        into.name = other.name.clone();
    } else if !is_generic_name(&other.name)
        && into.source == Source::Gaming
        && other.source == Source::Bluetooth
        && other.name.len() < into.name.len()
    {
        into.name = other.name.clone();
    }
    // Keep a stable canonical name id whenever we have a non-generic name so notices survive source changes.
    if !is_generic_name(&into.name) {
        let cid = canonical_id(&into.name);
        if !cid.is_empty() {
            into.id = cid;
        }
    }
}

/// Merge device battery readings from Bluetooth, Gaming.Input, XInput and Windows.Devices.Power
/// into a single deduplicated, stably sorted list.
pub fn merge(all: Vec<Device>) -> Vec<Device> {
    let mut non_xinput: Vec<Device> = Vec::new();
    let mut xinput: Vec<Device> = Vec::new();

    for mut d in all {
        d.name = d.name.trim().to_owned();
        if d.name.is_empty() {
            continue;
        }
        if let Level::Percent(p) = d.level {
            d.level = Level::Percent(p.min(100));
        }
        if d.id.is_empty() {
            d.id = canonical_id(&d.name);
        }
        if d.source == Source::XInput {
            xinput.push(d);
        } else if let Some(existing) = non_xinput.iter_mut().find(|e| same_device(e, &d)) {
            combine(existing, d);
        } else {
            if !is_generic_name(&d.name) {
                let cid = canonical_id(&d.name);
                if !cid.is_empty() {
                    d.id = cid;
                }
            }
            non_xinput.push(d);
        }
    }

    // Pair each generic XInput gamepad at most 1-to-1 with an unmatched XInput-compatible named gamepad.
    let mut paired = vec![false; non_xinput.len()];
    let mut out = non_xinput;
    for xd in xinput {
        if let Some(pos) = out.iter().position(|e| same_device(e, &xd)) {
            combine(&mut out[pos], xd);
            continue;
        }
        if xd.kind == Kind::Gamepad {
            if let Some(pos) = out.iter().enumerate().position(|(i, e)| !paired[i] && xinput_compatible(e)) {
                paired[pos] = true;
                combine(&mut out[pos], xd);
                continue;
            }
        }
        out.push(xd);
    }

    out.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())).then_with(|| a.id.cmp(&b.id)));
    out
}

/// Tracks low-battery notices with hysteresis: warns once at <= 15 % (or XInput empty/low)
/// when not charging, and stays silent for that device until it rises above 25 % again.
#[derive(Clone, Debug, Default)]
pub struct Notices {
    warned: HashSet<String>,
}

impl Notices {
    pub fn update(&mut self, devices: &[Device]) -> Vec<Device> {
        let mut alert = Vec::new();
        for d in devices {
            if d.level.is_recovered() {
                self.warned.remove(&d.id);
            } else if !d.charging && d.level.is_low() && self.warned.insert(d.id.clone()) {
                alert.push(d.clone());
            }
        }
        alert
    }
    pub fn warned(&self, id: &str) -> bool {
        self.warned.contains(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(id: &str, name: &str, kind: Kind, level: Level, charging: bool, source: Source) -> Device {
        Device { id: id.into(), name: name.into(), kind, level, charging, source }
    }

    #[test]
    fn low_battery_notice_fires_once_at_15_and_rearms_only_above_25() {
        let mut notices = Notices::default();
        let pad = |p, charging| vec![dev("xbox", "Xbox Wireless Controller", Kind::Gamepad, Level::Percent(p), charging, Source::Bluetooth)];

        // Normal charge: silent.
        assert!(notices.update(&pad(40, false)).is_empty());
        assert!(notices.update(&pad(16, false)).is_empty());

        // Drops to 15%: fires once.
        let first = notices.update(&pad(15, false));
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].id, "xbox");

        // Stays low or fluctuates between 10% and 25%: never repeats.
        for p in [15, 14, 10, 18, 25, 15, 12] {
            assert!(notices.update(&pad(p, false)).is_empty(), "must not repeat at {p}%");
        }

        // Brief disconnect and reconnect at 12%: still silent until > 25%.
        assert!(notices.update(&[]).is_empty());
        assert!(notices.update(&pad(12, false)).is_empty());

        // Plugged in and charging at 20%..25%: still armed (not > 25%).
        assert!(notices.update(&pad(20, true)).is_empty());
        assert!(notices.update(&pad(25, true)).is_empty());
        assert!(notices.update(&pad(14, false)).is_empty());

        // Rises to 26%: rearms!
        assert!(notices.update(&pad(26, true)).is_empty());
        assert!(!notices.warned("xbox"));

        // While charging at 12%: does NOT warn.
        assert!(notices.update(&pad(12, true)).is_empty());
        assert!(!notices.warned("xbox"));

        // Unplugged at 12%: warns again!
        let second = notices.update(&pad(12, false));
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].level, Level::Percent(12));
    }

    #[test]
    fn low_battery_notice_handles_xinput_levels_and_multiple_devices_independently() {
        let mut notices = Notices::default();
        let xpad = |level| dev("xinput:gamepad:0", "Xbox Controller", Kind::Gamepad, level, false, Source::XInput);
        let mouse = |p| dev("mx master 3s", "MX Master 3S", Kind::Mouse, Level::Percent(p), false, Source::Bluetooth);

        assert!(notices.update(&[xpad(Level::Full), mouse(50)]).is_empty());
        assert!(notices.update(&[xpad(Level::Medium), mouse(20)]).is_empty());

        let low1 = notices.update(&[xpad(Level::Low), mouse(20)]);
        assert_eq!(low1.len(), 1);
        assert_eq!(low1[0].id, "xinput:gamepad:0");

        // XInput drops further to Empty: still only warned once. Meanwhile mouse hits 15%.
        let low2 = notices.update(&[xpad(Level::Empty), mouse(15)]);
        assert_eq!(low2.len(), 1);
        assert_eq!(low2[0].id, "mx master 3s");

        // XInput back to Medium rearms gamepad only; mouse stays warned at 24%.
        assert!(notices.update(&[xpad(Level::Medium), mouse(24)]).is_empty());
        assert!(!notices.warned("xinput:gamepad:0"));
        assert!(notices.warned("mx master 3s"));

        let low3 = notices.update(&[xpad(Level::Low), mouse(14)]);
        assert_eq!(low3.len(), 1);
        assert_eq!(low3[0].id, "xinput:gamepad:0");
    }

    #[test]
    fn merge_deduplicates_same_device_across_bluetooth_gaming_xinput_and_power() {
        // Same Xbox gamepad seen by Bluetooth (80%), Gaming.Input (80%, charging), and XInput (Full).
        let merged = merge(vec![
            dev("bt:xbox", "Xbox Wireless Controller", Kind::Gamepad, Level::Percent(80), false, Source::Bluetooth),
            dev("wgi:1", "Xbox Wireless Controller", Kind::Gamepad, Level::Percent(80), true, Source::Gaming),
            dev("xinput:gamepad:0", "Xbox Controller", Kind::Gamepad, Level::Full, false, Source::XInput),
        ]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].name, "Xbox Wireless Controller");
        assert_eq!(merged[0].level, Level::Percent(80));
        assert!(merged[0].charging);
        assert_eq!(merged[0].kind, Kind::Gamepad);

        // Same headphones reported by Bluetooth and Windows.Devices.Power ("... Battery" suffix).
        let merged_hp = merge(vec![
            dev("bt:sony", "WH-1000XM5", Kind::Headphones, Level::Percent(64), false, Source::Bluetooth),
            dev("pwr:sony", "WH-1000XM5 Battery", Kind::Other, Level::Percent(64), true, Source::Power),
        ]);
        assert_eq!(merged_hp.len(), 1);
        assert_eq!(merged_hp[0].kind, Kind::Headphones);
        assert_eq!(merged_hp[0].level, Level::Percent(64));
        assert!(merged_hp[0].charging);

        // PlayStation DualSense over Bluetooth + separate Xbox USB-receiver controller via XInput must NOT merge!
        let two_pads = merge(vec![
            dev("bt:ps5", "DualSense Wireless Controller", Kind::Gamepad, Level::Percent(70), false, Source::Bluetooth),
            dev("xinput:gamepad:0", "Xbox Controller", Kind::Gamepad, Level::Low, false, Source::XInput),
        ]);
        assert_eq!(two_pads.len(), 2);

        // One Bluetooth Xbox controller + TWO XInput slots -> slot 0 merges with BT, slot 1 stays separate.
        let bt_plus_two_x = merge(vec![
            dev("bt:xbox", "Xbox Wireless Controller", Kind::Gamepad, Level::Percent(90), false, Source::Bluetooth),
            dev("xinput:gamepad:0", "Xbox Controller", Kind::Gamepad, Level::Full, false, Source::XInput),
            dev("xinput:gamepad:1", "Xbox Controller 2", Kind::Gamepad, Level::Low, false, Source::XInput),
        ]);
        assert_eq!(bt_plus_two_x.len(), 2);
        assert!(bt_plus_two_x.iter().any(|d| d.name == "Xbox Wireless Controller" && d.level == Level::Percent(90)));
        assert!(bt_plus_two_x.iter().any(|d| d.name == "Xbox Controller 2" && d.level == Level::Low));
    }

    #[test]
    fn classify_picks_expected_kind_from_category_and_name() {
        assert_eq!(classify("Xbox Wireless Controller", ""), Kind::Gamepad);
        assert_eq!(classify("DualSense Wireless Controller", ""), Kind::Gamepad);
        assert_eq!(classify("8BitDo Ultimate", ""), Kind::Gamepad);
        assert_eq!(classify("Геймпад", ""), Kind::Gamepad);
        assert_eq!(classify("Mystery Device", "Input.Gaming.Controller"), Kind::Gamepad);

        assert_eq!(classify("MX Master 3S", ""), Kind::Mouse);
        assert_eq!(classify("Razer Basilisk V3 Pro", ""), Kind::Mouse);
        assert_eq!(classify("Беспроводная мышь", ""), Kind::Mouse);
        assert_eq!(classify("Mystery Device", "Input.Mouse"), Kind::Mouse);

        assert_eq!(classify("Xbox Wireless Headset", ""), Kind::Headphones);
        assert_eq!(classify("AirPods Pro", ""), Kind::Headphones);
        assert_eq!(classify("WH-1000XM5", ""), Kind::Headphones);
        assert_eq!(classify("Наушники Sony", ""), Kind::Headphones);
        assert_eq!(classify("Mystery Device", "Audio.Headphones"), Kind::Headphones);

        assert_eq!(classify("Magic Keyboard", ""), Kind::Keyboard);
        assert_eq!(classify("Беспроводная клавиатура", ""), Kind::Keyboard);
        assert_eq!(classify("Mystery Device", "Input.Keyboard"), Kind::Keyboard);

        assert_eq!(classify("Keychron K2", ""), Kind::Other);
        assert_eq!(classify("JBL Flip 6", "Audio.Speaker"), Kind::Other);
        assert_eq!(classify("Surface Pen", ""), Kind::Other);
    }

    #[test]
    fn peripheral_battery_filter_excludes_laptop_acpi_batteries() {
        assert!(!is_peripheral_battery_id(r"\\?\ACPI#PNP0C0A#0#{72631e54-78a4-11d0-bcf7-00aa00b7b32a}"));
        assert!(!is_peripheral_battery_id(r"\\?\ROOT#COMPOSITEBATTERY#0000#{72631e54-78a4-11d0-bcf7-00aa00b7b32a}"));
        assert!(is_peripheral_battery_id(r"\\?\HID#VID_045E&PID_0B13#7&1234#{72631e54-78a4-11d0-bcf7-00aa00b7b32a}"));
        assert!(is_peripheral_battery_id(r"\\?\BTHLEDEVICE#{0000180f-0000-1000-8000-00805f9b34fb}#8&abcd"));
    }

    #[test]
    fn short_name_trims_filler_words_without_emptying() {
        assert_eq!(short_name("Xbox Wireless Controller"), "Xbox");
        assert_eq!(short_name("DualSense Wireless Controller"), "DualSense");
        assert_eq!(short_name("Pro Controller"), "Pro Controller");
        assert_eq!(short_name("Controller (Xbox One For Windows)"), "Controller");
        assert_eq!(short_name("WH-1000XM5 Stereo"), "WH-1000XM5");
        assert_eq!(short_name("MX Master 3S"), "MX Master 3S");
        assert_eq!(short_name("Wireless"), "Wireless");
    }
}
