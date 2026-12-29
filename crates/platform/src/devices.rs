//! Peripheral battery readings using documented Windows APIs only:
//! - Connected Bluetooth devices (reusing `net::paired_if_on`, which reads `{104EA319-...} 2`)
//! - `Windows.Gaming.Input` (`RawGameController` / `Gamepad::TryGetBatteryReport`)
//! - `XInputGetBatteryInformation` (wireless Xbox controllers and attached headsets, incl. USB receivers)
//! - `Windows.Devices.Power.Battery` (external HID/USB/Bluetooth batteries reported by Windows itself,
//!   excluding the computer's own ACPI battery)
//!
//! No vendor protocols, no drivers, no writing to HID devices.
use smooth_core::devices::{canonical_id, classify, is_peripheral_battery_id, Device, Kind, Level, Source};
use windows::core::HSTRING;
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::Power::{Battery, BatteryReport};
use windows::Gaming::Input::{Gamepad, RawGameController};
use windows::System::Power::BatteryStatus;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::UI::Input::XboxController::{
    XInputGetBatteryInformation, BATTERY_DEVTYPE_GAMEPAD, BATTERY_DEVTYPE_HEADSET,
    BATTERY_LEVEL_EMPTY, BATTERY_LEVEL_FULL, BATTERY_LEVEL_LOW, BATTERY_LEVEL_MEDIUM,
    BATTERY_TYPE_ALKALINE, BATTERY_TYPE_NIMH, XINPUT_BATTERY_INFORMATION,
};

/// Raw battery readings split between Bluetooth (shared with `net`) and non-Bluetooth Windows APIs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub bt: Vec<Device>,
    pub other: Vec<Device>,
}

/// Convert connected Bluetooth devices that have a known battery into `Device` entries.
pub fn bt_devices(list: &[crate::net::Bluetooth]) -> Vec<Device> {
    list.iter()
        .filter(|d| d.connected)
        .filter_map(|d| {
            let pct = d.battery?;
            Some(Device {
                id: canonical_id(&d.name),
                name: d.name.clone(),
                kind: d.kind,
                level: Level::Percent(pct.min(100)),
                charging: false,
                source: Source::Bluetooth,
            })
        })
        .collect()
}

/// Sample all documented Windows peripheral battery sources on a worker thread.
/// Never writes to HID devices and does not actively wake sleeping devices.
pub fn sample() -> Snapshot {
    let bt = bt_devices(&crate::net::paired_if_on());
    let mut other = gaming_input();
    other.extend(xinput());
    other.extend(power_batteries());
    Snapshot { bt, other }
}

fn report_level(report: &BatteryReport) -> Option<(u8, bool)> {
    let status = report.Status().ok()?;
    if status == BatteryStatus::NotPresent {
        return None;
    }
    let remaining = report.RemainingCapacityInMilliwattHours().ok()?.Value().ok()?;
    let full = report.FullChargeCapacityInMilliwattHours().ok()?.Value().ok()?;
    if full <= 0 || remaining < 0 {
        return None;
    }
    let pct = ((remaining as f64 / full as f64) * 100.0).round().clamp(0.0, 100.0) as u8;
    Some((pct, status == BatteryStatus::Charging))
}

fn gaming_input() -> Vec<Device> {
    let mut out = Vec::new();
    if let Ok(list) = RawGameController::RawGameControllers() {
        for c in list {
            let Ok(report) = c.TryGetBatteryReport() else { continue };
            let Some((pct, charging)) = report_level(&report) else { continue };
            let name = c
                .DisplayName()
                .ok()
                .map(|s| s.to_string())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "Gamepad".into());
            let id = c
                .NonRoamableId()
                .ok()
                .map(|s| s.to_string())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| canonical_id(&name));
            out.push(Device {
                id,
                name,
                kind: Kind::Gamepad,
                level: Level::Percent(pct),
                charging,
                source: Source::Gaming,
            });
        }
    }
    if out.is_empty() {
        if let Ok(list) = Gamepad::Gamepads() {
            for (idx, gp) in list.into_iter().enumerate() {
                let Ok(report) = gp.TryGetBatteryReport() else { continue };
                let Some((pct, charging)) = report_level(&report) else { continue };
                let raw = RawGameController::FromGameController(&gp).ok();
                let name = raw
                    .as_ref()
                    .and_then(|c| c.DisplayName().ok())
                    .map(|s| s.to_string())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| if idx == 0 { "Gamepad".into() } else { format!("Gamepad {}", idx + 1) });
                let id = raw
                    .as_ref()
                    .and_then(|c| c.NonRoamableId().ok())
                    .map(|s| s.to_string())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| canonical_id(&name));
                out.push(Device {
                    id,
                    name,
                    kind: Kind::Gamepad,
                    level: Level::Percent(pct),
                    charging,
                    source: Source::Gaming,
                });
            }
        }
    }
    out
}

fn xinput_level(info: XINPUT_BATTERY_INFORMATION) -> Option<Level> {
    if !matches!(info.BatteryType, BATTERY_TYPE_ALKALINE | BATTERY_TYPE_NIMH) {
        return None;
    }
    match info.BatteryLevel {
        BATTERY_LEVEL_EMPTY => Some(Level::Empty),
        BATTERY_LEVEL_LOW => Some(Level::Low),
        BATTERY_LEVEL_MEDIUM => Some(Level::Medium),
        BATTERY_LEVEL_FULL => Some(Level::Full),
        _ => None,
    }
}

fn xinput() -> Vec<Device> {
    let mut out = Vec::new();
    for index in 0..4u32 {
        let mut info = XINPUT_BATTERY_INFORMATION::default();
        if unsafe { XInputGetBatteryInformation(index, BATTERY_DEVTYPE_GAMEPAD, &mut info) } == ERROR_SUCCESS.0 {
            if let Some(level) = xinput_level(info) {
                let name = if index == 0 { "Xbox Controller".into() } else { format!("Xbox Controller {}", index + 1) };
                out.push(Device {
                    id: format!("xinput:gamepad:{index}"),
                    name,
                    kind: Kind::Gamepad,
                    level,
                    charging: false,
                    source: Source::XInput,
                });
            }
        }
        let mut head = XINPUT_BATTERY_INFORMATION::default();
        if unsafe { XInputGetBatteryInformation(index, BATTERY_DEVTYPE_HEADSET, &mut head) } == ERROR_SUCCESS.0 {
            if let Some(level) = xinput_level(head) {
                let name = if index == 0 { "Xbox Headset".into() } else { format!("Xbox Headset {}", index + 1) };
                out.push(Device {
                    id: format!("xinput:headset:{index}"),
                    name,
                    kind: Kind::Headphones,
                    level,
                    charging: false,
                    source: Source::XInput,
                });
            }
        }
    }
    out
}

fn power_batteries() -> Vec<Device> {
    let Ok(selector) = Battery::GetDeviceSelector() else { return vec![] };
    let Ok(all) = DeviceInformation::FindAllAsyncAqsFilter(&selector).and_then(|op| op.join()) else { return vec![] };
    let mut out = Vec::new();
    for info in all {
        if !info.IsEnabled().unwrap_or(false) {
            continue;
        }
        let Ok(id_h) = info.Id() else { continue };
        let id_str = id_h.to_string();
        if !is_peripheral_battery_id(&id_str) {
            continue;
        }
        let Ok(battery) = Battery::FromIdAsync(&HSTRING::from(&id_str)).and_then(|op| op.join()) else { continue };
        let Ok(report) = battery.GetReport() else { continue };
        let Some((pct, charging)) = report_level(&report) else { continue };
        let name = info.Name().ok().map(|s| s.to_string()).unwrap_or_default();
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        out.push(Device {
            id: canonical_id(name),
            name: name.to_owned(),
            kind: classify(name, ""),
            level: Level::Percent(pct),
            charging,
            source: Source::Power,
        });
    }
    out
}
