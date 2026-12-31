//! Connection, Wi-Fi networks, Bluetooth.
use crate::Post;
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;
use windows::core::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::*;
use windows::Devices::Radios::*;
use windows::Networking::Connectivity::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::WiFi::*;

pub(crate) mod bt_audio;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Wifi {
    pub ssid: String,
    /// 0–100.
    pub signal: u32,
    pub secure: bool,
    pub known: bool,
    pub connected: bool,
    /// What Windows calls it; not always the name of the network.
    pub profile: String,
    pub auth: i32,
    pub cipher: i32,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Bluetooth {
    /// AEP container id. Never substitute a display name for a missing id.
    pub id: String,
    pub audio: bool,
    pub link: Option<BtLink>,
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
    pub kind: smooth_core::devices::Kind,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BtLink {
    Connecting(u64),
    Disconnecting(u64),
    Removing(u64),
    Failed,
    RemoveFailed,
}
impl Bluetooth {
    fn pending(&self) -> Option<u64> {
        match self.link {
            Some(BtLink::Connecting(gen) | BtLink::Disconnecting(gen) | BtLink::Removing(gen)) => Some(gen),
            _ => None,
        }
    }

    pub fn removing(&self) -> bool {
        matches!(self.link, Some(BtLink::Removing(_)))
    }

    pub fn busy(&self) -> bool {
        self.pending().is_some()
    }

    pub fn clickable(&self) -> bool {
        self.audio && !self.id.is_empty() && !self.busy()
    }
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Net {
    pub online: bool,
    /// Name of the connection; the network's name on Wi-Fi.
    pub name: String,
    pub wireless: bool,
    /// 0–4.
    pub bars: u8,
    /// `None`: this computer has no such radio.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub networks: Vec<Wifi>,
    /// Windows wants the location permission before it lists networks.
    pub blocked: bool,
    /// A Wi-Fi scan is currently in progress.
    pub scanning: bool,
    /// The network that could not be joined last time.
    pub failed: Option<String>,
    pub devices: Vec<Bluetooth>,
    /// Last Bluetooth action issued by the UI / acknowledged by the network thread.
    pub bt_seq: u64,
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    /// Look around for networks and devices.
    Scan,
    /// Explicitly rescan Wi-Fi networks and report progress while scanning.
    ScanWifi,
    /// Read freshly discovered networks midway through an active scan.
    ScanPoll(u64),
    /// Finalise an active Wi-Fi scan for the given generation.
    ScanDone(u64),
    WifiPower(bool),
    BluetoothPower(bool, u64),
    BtLink(String, bool, u64),
    BtDone(String, u64, bool),
    BtCheck(String, u64, u8),
    BtRemove(String, u64),
    BtRemoveDone(String, u64, bool),
    Connect(String, Option<String>),
    /// See whether joining this network has worked; so many looks are left.
    Check(String, u8),
    Disconnect,
}

impl Net {
    pub fn request_bt_power(&mut self, on: bool) -> Cmd {
        self.bt_seq = self.bt_seq.wrapping_add(1);
        self.bluetooth = Some(on);
        if !on {
            for d in &mut self.devices {
                d.link = None;
            }
        }
        Cmd::BluetoothPower(on, self.bt_seq)
    }

    pub fn request_bt(&mut self, id: String, connect: bool) -> Option<Cmd> {
        let gen = self.bt_seq.wrapping_add(1);
        if !self.begin_bt(&id, connect, gen) {
            return None;
        }
        self.bt_seq = gen;
        Some(Cmd::BtLink(id, connect, gen))
    }

    fn begin_bt(&mut self, id: &str, connect: bool, gen: u64) -> bool {
        let Some(d) = self.devices.iter_mut().find(|d| d.id == id) else { return false };
        if self.bluetooth != Some(true) || !d.clickable() || d.connected == connect {
            return false;
        }
        d.link = Some(if connect { BtLink::Connecting(gen) } else { BtLink::Disconnecting(gen) });
        true
    }

    pub fn request_bt_remove(&mut self, id: String) -> Option<Cmd> {
        let gen = self.bt_seq.wrapping_add(1);
        if !self.begin_bt_remove(&id, gen) {
            return None;
        }
        self.bt_seq = gen;
        Some(Cmd::BtRemove(id, gen))
    }

    fn begin_bt_remove(&mut self, id: &str, gen: u64) -> bool {
        let Some(d) = self.devices.iter_mut().find(|d| d.id == id) else { return false };
        if self.bluetooth != Some(true) || d.id.is_empty() || d.busy() {
            return false;
        }
        d.link = Some(BtLink::Removing(gen));
        true
    }

    fn finish_bt_remove(&mut self, id: &str, gen: u64, ok: bool) -> bool {
        let Some(d) = self.devices.iter_mut().find(|d| d.id == id && matches!(d.link, Some(BtLink::Removing(g)) if g == gen)) else {
            return false;
        };
        // Windows may list the device for a moment longer: it must not stay busy for good.
        d.link = (!ok).then_some(BtLink::RemoveFailed);
        ok
    }

    /// A Wi-Fi update may already be queued when the user clicks a device.
    pub fn keep_pending_bt(&mut self, shown: &Net) {
        if self.bt_seq < shown.bt_seq {
            self.bt_seq = shown.bt_seq;
            self.bluetooth = shown.bluetooth;
            self.devices.clone_from(&shown.devices);
        }
    }

    fn refresh_bt(&mut self, mut devices: Vec<Bluetooth>) {
        if self.bluetooth != Some(true) {
            self.devices.clear();
            return;
        }
        for d in devices.iter_mut().filter(|d| !d.id.is_empty()) {
            // Removal state belongs to the device id even across disconnect/non-audio transitions;
            // connection state stays until the target connected bit is reached on audio devices.
            d.link = self.devices.iter().find(|o| o.id == d.id).and_then(|o| match o.link {
                Some(BtLink::Removing(_) | BtLink::RemoveFailed) => o.link,
                Some(_) if d.audio && o.connected == d.connected => o.link,
                _ => None,
            });
        }
        self.devices = devices;
    }

    fn pending_bt(&mut self, id: &str, gen: u64) -> Option<&mut Bluetooth> {
        self.devices.iter_mut().find(|d| d.id == id && d.pending() == Some(gen))
    }

    fn check_bt(&mut self, id: String, gen: u64, left: u8) -> Option<Cmd> {
        let d = self.pending_bt(&id, gen)?;
        if left == 0 {
            d.link = Some(BtLink::Failed);
            None
        } else {
            Some(Cmd::BtCheck(id, gen, left - 1))
        }
    }
}

#[derive(Default)]
struct ScanTracker {
    gen: u64,
    active: bool,
}
impl ScanTracker {
    fn start(&mut self) -> u64 {
        self.gen = self.gen.wrapping_add(1);
        self.active = true;
        self.gen
    }
    fn poll(&self, gen: u64) -> bool {
        self.active && self.gen == gen
    }
    fn finish(&mut self, gen: u64) -> bool {
        if self.active && self.gen == gen {
            self.active = false;
            true
        } else {
            false
        }
    }
    fn cancel(&mut self) {
        self.gen = self.gen.wrapping_add(1);
        self.active = false;
    }
    fn active(&self) -> bool {
        self.active
    }
}

fn radio(kind: RadioKind) -> Option<Radio> {
    Radio::GetRadiosAsync().ok()?.join().ok()?.into_iter().find(|r| r.Kind().is_ok_and(|k| k == kind))
}
fn power(kind: RadioKind, on: bool) {
    let _ = Radio::RequestAccessAsync().and_then(|a| a.join());
    if let Some(r) = radio(kind) {
        let _ = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off }).and_then(|a| a.join());
    }
}

fn status(n: &mut Net) {
    (n.online, n.name, n.wireless, n.bars) = (false, String::new(), false, 0);
    let Ok(p) = NetworkInformation::GetInternetConnectionProfile() else { return };
    n.online = p.GetNetworkConnectivityLevel().is_ok_and(|l| l == NetworkConnectivityLevel::InternetAccess);
    n.wireless = p.IsWlanConnectionProfile().unwrap_or(false);
    n.name = p.ProfileName().map(|s| s.to_string()).unwrap_or_default();
    n.bars = p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(4).min(4);
}

struct Wlan {
    handle: HANDLE,
    interface: GUID,
}
impl Wlan {
    fn open() -> Option<Wlan> {
        unsafe {
            let (mut v, mut h) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut v, &mut h) != 0 {
                return None;
            }
            let mut l = std::ptr::null_mut();
            let mut w = Wlan { handle: h, interface: GUID::zeroed() };
            if WlanEnumInterfaces(h, None, &mut l) != 0 || l.is_null() {
                return None;
            }
            let found = (*l).dwNumberOfItems > 0;
            if found {
                w.interface = (*l).InterfaceInfo[0].InterfaceGuid;
            }
            WlanFreeMemory(l as _);
            found.then_some(w)
        }
    }
    fn list(&self) -> std::result::Result<Vec<Wifi>, u32> {
        unsafe {
            let mut l = std::ptr::null_mut();
            let r = WlanGetAvailableNetworkList(self.handle, &self.interface, 0, None, &mut l);
            if r != 0 || l.is_null() {
                return Err(r);
            }
            let mut out: Vec<Wifi> = vec![];
            for n in std::slice::from_raw_parts((*l).Network.as_ptr(), (*l).dwNumberOfItems as usize) {
                let s = &n.dot11Ssid;
                let ssid = String::from_utf8_lossy(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]).into_owned();
                if ssid.is_empty() {
                    continue;
                }
                let w = Wifi {
                    ssid,
                    signal: n.wlanSignalQuality,
                    secure: n.bSecurityEnabled.as_bool(),
                    known: n.dwFlags & 2 != 0,
                    connected: n.dwFlags & 1 != 0,
                    profile: crate::util::text(&n.strProfileName),
                    auth: n.dot11DefaultAuthAlgorithm.0,
                    cipher: n.dot11DefaultCipherAlgorithm.0,
                };
                match out.iter_mut().find(|o| o.ssid == w.ssid) {
                    Some(o) => {
                        o.signal = o.signal.max(w.signal);
                        o.known |= w.known;
                        // Two different ones can have the same name. Better to ask for a password in vain.
                        if w.secure && (!o.secure || w.auth == DOT11_AUTH_ALGO_WPA3_SAE.0) {
                            (o.auth, o.cipher) = (w.auth, w.cipher);
                        }
                        o.secure |= w.secure;
                        if o.profile.is_empty() {
                            o.profile = w.profile;
                        }
                        o.connected |= w.connected;
                    }
                    None => out.push(w),
                }
            }
            WlanFreeMemory(l as _);
            out.sort_by_key(|w| (!w.connected, !w.known, std::cmp::Reverse(w.signal)));
            Ok(out)
        }
    }
    /// Try a new key in memory. A failed attempt leaves saved profiles intact.
    fn connect(&self, ssid: &str, password: Option<&str>) -> Option<bool> {
        let list = self.list().ok()?;
        let w = list.iter().find(|w| w.ssid == ssid)?;
        let temporary = password.is_some() || !w.known;
        let (mode, name) = if temporary {
            let xml = match password {
                Some(p) if w.secure && !p.is_empty() => protected(ssid, p, w.auth, w.cipher)?,
                None if !w.secure => profile(ssid, ""),
                _ => return None,
            };
            (wlan_connection_mode_temporary_profile, HSTRING::from(xml))
        } else {
            (wlan_connection_mode_profile, HSTRING::from(&w.profile))
        };
        let c = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: mode, strProfile: PCWSTR(name.as_ptr()), dot11BssType: dot11_BSS_type_infrastructure, ..Default::default() };
        (unsafe { WlanConnect(self.handle, &self.interface, &c, None) } == 0).then_some(temporary)
    }
    fn save_connected(&self, ssid: &str) {
        unsafe {
            WlanSaveTemporaryProfile(self.handle, &self.interface, &HSTRING::from(ssid), None, 0, false, None);
        }
    }
}
impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.handle, None);
        }
    }
}
fn protected(ssid: &str, password: &str, auth: i32, cipher: i32) -> Option<String> {
    let name = match DOT11_AUTH_ALGORITHM(auth) {
        DOT11_AUTH_ALGO_WPA3_SAE => "WPA3SAE",
        DOT11_AUTH_ALGO_WPA_PSK => "WPAPSK",
        DOT11_AUTH_ALGO_RSNA_PSK => "WPA2PSK",
        _ => return None,
    };
    let encryption = if cipher == DOT11_CIPHER_ALGO_TKIP.0 && name != "WPA3SAE" { "TKIP" } else { "AES" };
    Some(profile_xml(ssid, password, name, encryption))
}
fn profile(ssid: &str, password: &str) -> String {
    profile_xml(ssid, password, "WPA2PSK", "AES")
}
fn profile_xml(ssid: &str, password: &str, auth: &str, cipher: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let security = if password.is_empty() {
        "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".to_string()
    } else {
        format!("<authEncryption><authentication>{auth}</authentication><encryption>{cipher}</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", esc(password))
    };
    // Anybody can put up an open network with the same name, so those are never joined unasked.
    let mode = if password.is_empty() { "manual" } else { "auto" };
    let s = esc(ssid);
    format!("<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{s}</name><SSIDConfig><SSID><name>{s}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>{mode}</connectionMode><MSM><security>{security}</security></MSM></WLANProfile>")
}

fn prop_guid(props: &windows_collections::IMapView<HSTRING, IInspectable>, key: &HSTRING) -> Option<GUID> {
    let v = props.Lookup(key).ok()?;
    v.cast::<windows::Foundation::IReference<GUID>>()
        .and_then(|r| r.Value())
        .or_else(|_| v.cast::<windows::Foundation::IPropertyValue>()?.GetGuid())
        .ok()
}

fn prop_strings(props: &windows_collections::IMapView<HSTRING, IInspectable>, key: &HSTRING) -> String {
    let Ok(v) = props.Lookup(key) else { return String::new() };
    let Ok(pv) = v.cast::<windows::Foundation::IPropertyValue>() else { return String::new() };
    let mut arr = Array::<HSTRING>::new();
    if pv.GetStringArray(&mut arr).is_ok() {
        return arr.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(" ");
    }
    pv.GetString().map(|s| s.to_string()).unwrap_or_default()
}

/// Read paired Bluetooth devices and their Windows-reported battery levels when the Bluetooth radio is on.
/// Uses the Windows PnP/AEP property cache only and does not open radio connections to sleeping devices.
pub fn paired_if_on() -> Vec<Bluetooth> {
    if radio(RadioKind::Bluetooth).is_some_and(|r| r.State().is_ok_and(|s| s == RadioState::On)) {
        paired(false)
    } else {
        vec![]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AepEntry {
    aep_id: String,
    container: String,
    #[cfg_attr(not(test), allow(dead_code))]
    name: String,
}

fn matching_aep_ids(entries: &[AepEntry], container_id: &str) -> Vec<String> {
    if container_id.is_empty() {
        return Vec::new();
    }
    let mut ids = Vec::new();
    for e in entries {
        if !e.aep_id.is_empty()
            && !e.container.is_empty()
            && e.container.eq_ignore_ascii_case(container_id)
            && !ids.iter().any(|seen: &String| seen.eq_ignore_ascii_case(&e.aep_id))
        {
            ids.push(e.aep_id.clone());
        }
    }
    ids
}

fn paired_selector(selector: Result<HSTRING>) -> Result<Vec<(DeviceInformation, Bluetooth, AepEntry)>> {
    const CONNECTED: &HSTRING = h!("System.Devices.Aep.IsConnected");
    const CATEGORY: &HSTRING = h!("System.Devices.Aep.Category");
    const AEP_CONTAINER: &HSTRING = h!("System.Devices.Aep.ContainerId");
    let props: windows_collections::IIterable<HSTRING> = vec![CONNECTED.clone(), CATEGORY.clone(), AEP_CONTAINER.clone()].into();
    let all = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&selector?, &props)?.join()?;
    Ok(all
        .into_iter()
        .filter_map(|d| {
            let aep_id = d.Id().ok()?.to_string();
            let p = d.Properties().ok()?;
            let on = p.Lookup(CONNECTED).ok().and_then(|v| v.cast::<windows::Foundation::IReference<bool>>().ok()?.Value().ok()).unwrap_or(false);
            let name = d.Name().ok()?.to_string();
            let category = prop_strings(&p, CATEGORY);
            let id = bt_audio::container(prop_guid(&p, AEP_CONTAINER));
            let kind = smooth_core::devices::classify(&name, &category);
            let entry = AepEntry { aep_id, container: id.clone(), name: name.clone() };
            let bt = Bluetooth { id, name, connected: on, kind, ..Default::default() };
            Some((d, bt, entry))
        })
        .collect())
}

fn unpair_container(container_id: &str) -> bool {
    if container_id.is_empty() {
        return false;
    }
    let mut pairs = Vec::new();
    let mut both_ok = true;
    for sel in [
        BluetoothDevice::GetDeviceSelectorFromPairingState(true),
        BluetoothLEDevice::GetDeviceSelectorFromPairingState(true),
    ] {
        match paired_selector(sel) {
            Ok(found) => {
                for (info, _, entry) in found {
                    pairs.push((info, entry));
                }
            }
            Err(_) => both_ok = false,
        }
    }
    let entries: Vec<_> = pairs.iter().map(|(_, e)| e.clone()).collect();
    let targets = matching_aep_ids(&entries, container_id);
    if targets.is_empty() {
        return both_ok;
    }
    let mut all_ok = true;
    for aep_id in targets {
        let Some((info, _)) = pairs.iter().find(|(_, e)| e.aep_id.eq_ignore_ascii_case(&aep_id)) else {
            continue;
        };
        let status = info
            .Pairing()
            .and_then(|p| p.UnpairAsync())
            .and_then(|op| op.join())
            .and_then(|res| res.Status());
        match status {
            Ok(s) if matches!(s, DeviceUnpairingResultStatus::Unpaired | DeviceUnpairingResultStatus::AlreadyUnpaired) => {}
            _ => all_ok = false,
        }
    }
    all_ok
}

fn paired(audio: bool) -> Vec<Bluetooth> {
    const DEV_CONTAINER: &HSTRING = h!("System.Devices.ContainerId");
    const BATTERY: &HSTRING = h!("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2");
    let mut out: Vec<Bluetooth> = paired_selector(BluetoothDevice::GetDeviceSelectorFromPairingState(true))
        .unwrap_or_default()
        .into_iter()
        .map(|(_, bt, _)| bt)
        .collect();
    let classic = out.len();
    out.extend(
        paired_selector(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true))
            .unwrap_or_default()
            .into_iter()
            .map(|(_, bt, _)| bt),
    );
    if audio {
        bt_audio::mark(&mut out);
    }
    merge_paired(&mut out, classic);
    // Battery levels hang on a driver-level device with the same container id or a similar name.
    if out.iter().any(|d| d.connected) {
        let levels = || -> Result<Vec<(String, Option<GUID>, u8)>> {
            let props: windows_collections::IIterable<HSTRING> = vec![BATTERY.clone(), DEV_CONTAINER.clone()].into();
            let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(h!("System.Devices.DeviceInstanceId:~<\"BTH\""), &props, DeviceInformationKind::Device)?.join()?;
            Ok(all
                .into_iter()
                .filter_map(|d| {
                    let p = d.Properties().ok()?;
                    let v = p.Lookup(BATTERY).ok()?.cast::<windows::Foundation::IReference<u8>>().ok()?.Value().ok()?;
                    let container = prop_guid(&p, DEV_CONTAINER);
                    Some((d.Name().ok()?.to_string(), container, v))
                })
                .collect())
        };
        for (name, cid, v) in levels().unwrap_or_default() {
            let id = bt_audio::container(cid);
            let pos = out.iter().position(|d| d.connected && !id.is_empty() && d.id == id)
                .or_else(|| out.iter().position(|d| d.connected && name.starts_with(&d.name)));
            if let Some(i) = pos {
                out[i].battery = Some(v.min(100));
            }
        }
    }
    out.retain(|d| !d.name.is_empty());
    out.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
    out
}

fn merge_paired(out: &mut Vec<Bluetooth>, classic: usize) {
    let le = out.split_off(classic);
    for mut d in le {
        // Prefer an exact container, even when two headsets have identical names.
        // Keep the old classic/LE name fallback only for unambiguous companions.
        let same = out.iter().position(|o| !d.id.is_empty() && o.id == d.id);
        let pos = same.or_else(|| {
            let mut candidates = out[..classic].iter().enumerate().filter(|(_, o)| o.name == d.name);
            let (i, o) = candidates.next()?;
            (candidates.next().is_none() && !(o.audio && d.audio) && !o.name.is_empty()).then_some(i)
        });
        let Some(i) = pos else {
            out.push(d);
            continue;
        };
        let o = &mut out[i];
        // Keep the entire matched record, including its own id and profile state.
        if d.audio && !o.audio {
            std::mem::swap(o, &mut d);
        }
        if o.name.is_empty() {
            o.name = d.name;
        }
        if o.kind == smooth_core::devices::Kind::Other {
            o.kind = d.kind;
        }
        if !o.audio {
            if o.id.is_empty() {
                o.id = d.id;
            }
            o.connected |= d.connected;
        }
    }
}

pub fn start(post: Post<Net>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("network", move || {
        let send = own.clone();
        let _ = NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(move |_| {
            let _ = send.send(Cmd::Refresh);
            Ok(())
        }));
        for kind in [RadioKind::WiFi, RadioKind::Bluetooth] {
            if let Some(r) = radio(kind) {
                let send = own.clone();
                let _ = r.StateChanged(&windows::Foundation::TypedEventHandler::new(move |_, _| {
                    let _ = send.send(Cmd::Refresh);
                    Ok(())
                }));
                // Keep it: the event dies with the object.
                std::mem::forget(r);
            }
        }
        let mut net = Net::default();
        let mut last = None;
        let mut tracker = ScanTracker::default();
        // A device can disappear and reappear before its blocking call returns.
        let mut running = std::collections::HashMap::new();
        for cmd in std::iter::once(Cmd::Refresh).chain(rx) {
            let scan = matches!(cmd, Cmd::Scan);
            let scan_wifi = matches!(cmd, Cmd::ScanWifi);
            let mut read_wifi = false;
            let mut read_bt = false;
            let mut check_bt = None;
            match cmd {
                Cmd::WifiPower(on) => {
                    if !on {
                        tracker.cancel();
                        net.scanning = false;
                    }
                    power(RadioKind::WiFi, on);
                }
                Cmd::BluetoothPower(on, gen) => {
                    net.bt_seq = gen;
                    power(RadioKind::Bluetooth, on);
                }
                Cmd::BtLink(id, connect, gen) => {
                    if gen <= net.bt_seq {
                        continue;
                    }
                    net.bt_seq = gen;
                    if !running.contains_key(&id) && net.begin_bt(&id, connect, gen) {
                        running.insert(id.clone(), gen);
                        let send = own.clone();
                        crate::util::thread("bluetooth audio", move || {
                            let accepted = bt_audio::request(&id, connect);
                            let _ = send.send(Cmd::BtDone(id, gen, accepted));
                        });
                    }
                }
                Cmd::BtDone(id, gen, accepted) => {
                    if running.get(&id) != Some(&gen) {
                        continue;
                    }
                    running.remove(&id);
                    if net.pending_bt(&id, gen).is_none() {
                        continue;
                    }
                    check_bt = Some((id, gen, if accepted { 15 } else { 0 }));
                }
                Cmd::BtCheck(id, gen, left) => {
                    if net.pending_bt(&id, gen).is_none() {
                        continue;
                    }
                    check_bt = Some((id, gen, left));
                }
                Cmd::BtRemove(id, gen) => {
                    if gen <= net.bt_seq {
                        continue;
                    }
                    net.bt_seq = gen;
                    if !running.contains_key(&id) && net.begin_bt_remove(&id, gen) {
                        running.insert(id.clone(), gen);
                        let send = own.clone();
                        crate::util::thread("bluetooth unpair", move || {
                            let ok = unpair_container(&id);
                            let _ = send.send(Cmd::BtRemoveDone(id, gen, ok));
                        });
                    }
                }
                Cmd::BtRemoveDone(id, gen, ok) => {
                    if running.get(&id) != Some(&gen) {
                        continue;
                    }
                    running.remove(&id);
                    if net.finish_bt_remove(&id, gen, ok) {
                        read_bt = true;
                    }
                }
                Cmd::ScanPoll(gen) => {
                    read_wifi = tracker.poll(gen);
                }
                Cmd::ScanDone(gen) => {
                    if tracker.finish(gen) {
                        read_wifi = true;
                        net.scanning = false;
                    }
                }
                Cmd::Connect(ssid, pw) => {
                    net.failed = None;
                    match Wlan::open().and_then(|w| w.connect(&ssid, pw.as_deref())) {
                        Some(true) => later(&own, 1500, Cmd::Check(ssid, 10)),
                        Some(false) => {}
                        None => net.failed = Some(ssid),

                    }
                    later(&own, 2500, Cmd::Scan);
                }
                Cmd::Check(ssid, left) => {
                    if let Some(w) = Wlan::open() {
                        let on = w.list().is_ok_and(|l| l.iter().any(|w| w.ssid == ssid && w.connected));
                        if on {
                            later(&own, 0, Cmd::Scan);
                            w.save_connected(&ssid);
                        } else if left > 0 {
                            later(&own, 1500, Cmd::Check(ssid, left - 1));
                        } else {
                            // No saved profile was changed.
                            net.failed = Some(ssid);
                            later(&own, 0, Cmd::Scan);
                        }
                    }
                }
                Cmd::Disconnect => unsafe {
                    if let Some(w) = Wlan::open() {
                        WlanDisconnect(w.handle, &w.interface, None);
                    }
                },
                _ => {}
            }
            status(&mut net);
            let on = |k| radio(k).map(|r| r.State().is_ok_and(|s| s == RadioState::On));
            let was_on = net.bluetooth == Some(true);
            (net.wifi, net.bluetooth) = (on(RadioKind::WiFi), on(RadioKind::Bluetooth));
            if net.bluetooth != Some(true) {
                net.refresh_bt(vec![]);
            } else if scan || check_bt.is_some() || read_bt || !was_on && last.is_some() {
                net.refresh_bt(paired(true));
            }
            if let Some((id, gen, left)) = check_bt {
                if let Some(next) = net.check_bt(id, gen, left) {
                    later(&own, 1000, next);
                }
            }
            if net.wifi != Some(true) {
                tracker.cancel();
                net.scanning = false;
            }
            if scan_wifi && net.wifi == Some(true) {
                if let Some(w) = Wlan::open() {
                    let gen = tracker.start();
                    net.scanning = true;
                    if last.as_ref() != Some(&net) {
                        last = Some(net.clone());
                        post(net.clone());
                    }
                    let rc = unsafe { WlanScan(w.handle, &w.interface, None, None, None) };
                    match w.list() {
                        Ok(l) => (net.networks, net.blocked) = (l, false),
                        Err(e) => net.blocked = e == ERROR_ACCESS_DENIED.0,
                    }
                    if net.blocked || rc == ERROR_ACCESS_DENIED.0 {
                        net.blocked = true;
                        tracker.cancel();
                        net.scanning = false;
                    } else {
                        later(&own, 1500, Cmd::ScanPoll(gen));
                        later(&own, 3200, Cmd::ScanDone(gen));
                    }
                } else {
                    tracker.cancel();
                    net.scanning = false;
                }
            } else if scan {
                if let Some(w) = Wlan::open() {
                    unsafe { WlanScan(w.handle, &w.interface, None, None, None) };
                    match w.list() {
                        Ok(l) => (net.networks, net.blocked) = (l, false),
                        Err(e) => net.blocked = e == ERROR_ACCESS_DENIED.0,
                    }
                }
                if net.blocked {
                    tracker.cancel();
                    net.scanning = false;
                }
            } else if read_wifi && net.wifi == Some(true) {
                if let Some(w) = Wlan::open() {
                    match w.list() {
                        Ok(l) => (net.networks, net.blocked) = (l, false),
                        Err(e) => net.blocked = e == ERROR_ACCESS_DENIED.0,
                    }
                }
                if net.blocked {
                    tracker.cancel();
                    net.scanning = false;
                }
            }
            net.scanning = tracker.active() && net.wifi == Some(true) && !net.blocked;
            if last.as_ref() != Some(&net) {
                last = Some(net.clone());
                post(net.clone());
            }
        }
    });
    tx
}
fn later(tx: &Sender<Cmd>, ms: u64, c: Cmd) {
    let tx = tx.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        let _ = tx.send(c);
    });
}

#[cfg(test)]
mod tests {
    use super::{Bluetooth, BtLink, Cmd, Net};

    fn headset(connected: bool) -> Bluetooth {
        Bluetooth { id: "buds".into(), name: "Buds".into(), audio: true, connected, ..Default::default() }
    }

    #[test]
    fn bluetooth_click_is_immediate_and_only_real_state_completes_it() {
        let mut net = Net { bluetooth: Some(true), devices: vec![headset(false)], ..Default::default() };
        let mut queued = net.clone();
        assert!(matches!(net.request_bt("buds".into(), true), Some(Cmd::BtLink(_, true, 1))));
        assert!(net.request_bt("buds".into(), true).is_none());
        queued.keep_pending_bt(&net);
        assert_eq!(queued.devices[0].link, Some(BtLink::Connecting(1)));
        net.refresh_bt(vec![headset(false)]);
        assert!(matches!(net.check_bt("buds".into(), 1, 15), Some(Cmd::BtCheck(_, 1, 14))));
        net.refresh_bt(vec![headset(true)]);
        assert_eq!(net.devices[0].link, None);
        assert!(net.request_bt("buds".into(), true).is_none());
        assert!(matches!(net.request_bt("buds".into(), false), Some(Cmd::BtLink(_, false, 2))));
        assert!(net.check_bt("buds".into(), 1, 0).is_none());
        assert_eq!(net.devices[0].link, Some(BtLink::Disconnecting(2)));
        net.refresh_bt(vec![headset(false)]);
        assert_eq!(net.devices[0].link, None);
    }

    #[test]
    fn bluetooth_timeout_retry_and_cancel() {
        let mut net = Net { bluetooth: Some(true), devices: vec![headset(false)], ..Default::default() };
        assert!(net.request_bt("buds".into(), true).is_some());
        assert!(net.check_bt("buds".into(), 1, 0).is_none());
        net.refresh_bt(vec![headset(false)]);
        assert_eq!(net.devices[0].link, Some(BtLink::Failed));
        assert!(net.request_bt("buds".into(), true).is_some());
        assert_eq!(net.devices[0].link, Some(BtLink::Connecting(2)));
        assert!(net.check_bt("buds".into(), 2, 0).is_none());
        net.refresh_bt(vec![headset(true)]);
        assert_eq!(net.devices[0].link, None);
        assert!(net.request_bt("buds".into(), false).is_some());
        net.refresh_bt(vec![]);
        net.refresh_bt(vec![headset(true)]);
        assert_eq!(net.devices[0].link, None);
        assert!(net.request_bt("buds".into(), false).is_some());
        let mut queued = net.clone();
        assert!(matches!(net.request_bt_power(false), Cmd::BluetoothPower(false, 5)));
        queued.keep_pending_bt(&net);
        assert_eq!(queued.bluetooth, Some(false));
        assert_eq!(queued.devices[0].link, None);
        net.refresh_bt(vec![headset(true)]);
        assert!(net.devices.is_empty() && net.check_bt("buds".into(), 4, 0).is_none());
    }

    #[test]
    fn bluetooth_companions_do_not_replace_the_audio_container() {
        let companion = Bluetooth { id: "other".into(), name: "Buds".into(), connected: true, ..Default::default() };
        let mut devices = vec![headset(false), companion.clone()];
        super::merge_paired(&mut devices, 1);
        assert_eq!(devices, [headset(false)]);
        let mut devices = vec![companion, headset(false)];
        super::merge_paired(&mut devices, 1);
        assert_eq!(devices, [headset(false)]);
        let other = Bluetooth { id: "second".into(), ..headset(true) };
        devices.push(other);
        super::merge_paired(&mut devices, 1);
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[1].id, "second");
    }

    #[test]
    fn personal_profiles_follow_the_access_point() {
        assert!(super::protected("x", "12345678", 9, 4).unwrap().contains(">WPA3SAE<"));
        let old = super::protected("x", "12345678", 4, 2).unwrap();
        assert!(old.contains(">WPAPSK<") && old.contains(">TKIP<"));
        assert!(super::protected("x", "12345678", 6, 4).is_none());
    }
    #[test]
    fn names_cannot_break_the_profile() {
        let p = super::profile("a<b>&\"c", "p&<w");
        assert!(p.contains("<name>a&lt;b&gt;&amp;&quot;c</name>") && p.contains("<keyMaterial>p&amp;&lt;w</keyMaterial>"));
        let open = super::profile("open", "");
        assert!(!open.contains("sharedKey") && open.contains(">manual<") && p.contains(">auto<"));
    }
    #[test]
    fn wifi_scan_tracker_handles_overlap_and_cancel() {
        let mut t = super::ScanTracker::default();
        assert!(!t.active());
        let g1 = t.start();
        assert!(t.active() && t.poll(g1));
        let g2 = t.start();
        assert!(!t.poll(g1) && !t.finish(g1) && t.active());
        assert!(t.poll(g2) && t.finish(g2) && !t.active());
        let g3 = t.start();
        t.cancel();
        assert!(!t.active() && !t.poll(g3) && !t.finish(g3));
    }

    #[test]
    fn unpair_selects_only_matching_container_entries() {
        let entries = [
            super::AepEntry { aep_id: "bth-buds-classic".into(), container: "{AAAA-1111}".into(), name: "WH-1000XM5".into() },
            super::AepEntry { aep_id: "bthle-buds-le".into(), container: "{aaaa-1111}".into(), name: "LE_WH-1000XM5".into() },
            super::AepEntry { aep_id: "bth-buds-clone".into(), container: "{BBBB-2222}".into(), name: "WH-1000XM5".into() },
            super::AepEntry { aep_id: "bth-no-container".into(), container: String::new(), name: "WH-1000XM5".into() },
        ];
        assert_eq!(
            super::matching_aep_ids(&entries, "{AAAA-1111}"),
            ["bth-buds-classic", "bthle-buds-le"]
        );
        assert!(super::matching_aep_ids(&entries, "").is_empty());
        assert!(super::matching_aep_ids(&entries, "{CCCC-3333}").is_empty());
    }

    #[test]
    fn bluetooth_remove_state_machine_handles_success_failure_double_click_and_bt_off() {
        let keyboard = Bluetooth { id: "kbd".into(), name: "Magic Keyboard".into(), audio: false, connected: true, ..Default::default() };

        // Double click & one operation per device & background scan preservation & success.
        let mut net = Net { bluetooth: Some(true), devices: vec![headset(true), keyboard.clone()], ..Default::default() };
        let mut queued = net.clone();
        assert!(matches!(net.request_bt_remove("kbd".into()), Some(Cmd::BtRemove(id, 1)) if id == "kbd"));
        assert_eq!(net.devices[1].link, Some(BtLink::Removing(1)));
        assert!(net.devices[1].removing());
        assert!(net.request_bt_remove("kbd".into()).is_none(), "double click while removing");
        assert!(net.request_bt("buds".into(), false).is_some(), "other device stays independent");
        // Audio device currently removing rejects connect/disconnect too.
        let mut audio_net = Net { bluetooth: Some(true), devices: vec![headset(false)], ..Default::default() };
        assert!(matches!(audio_net.request_bt_remove("buds".into()), Some(Cmd::BtRemove(_, 1))));
        assert!(!audio_net.devices[0].clickable());
        assert!(audio_net.request_bt("buds".into(), true).is_none());

        queued.keep_pending_bt(&net);
        assert_eq!(queued.devices[1].link, Some(BtLink::Removing(1)));
        // Non-audio Removing persists across background scan (even if disconnected mid-unpair).
        let mut kbd_disconnected = keyboard.clone();
        kbd_disconnected.connected = false;
        net.refresh_bt(vec![headset(true), kbd_disconnected]);
        assert_eq!(net.devices[1].link, Some(BtLink::Removing(1)));
        // Stale generation completion is ignored, real generation triggers re-read and row leaves on refresh.
        assert!(!net.finish_bt_remove("kbd", 99, true));
        assert!(net.finish_bt_remove("kbd", 1, true));
        net.refresh_bt(vec![headset(true), keyboard.clone()]);
        assert!(!net.devices[1].busy(), "a late list must not leave the row removing");
        net.refresh_bt(vec![headset(true)]);
        assert_eq!(net.devices.len(), 1);

        // Failure leaves device with RemoveFailed and allows retrying removal.
        let mut fail_net = Net { bluetooth: Some(true), devices: vec![keyboard.clone()], ..Default::default() };
        assert!(matches!(fail_net.request_bt_remove("kbd".into()), Some(Cmd::BtRemove(_, 1))));
        assert!(!fail_net.finish_bt_remove("kbd", 1, false));
        assert_eq!(fail_net.devices[0].link, Some(BtLink::RemoveFailed));
        fail_net.refresh_bt(vec![keyboard]);
        assert_eq!(fail_net.devices[0].link, Some(BtLink::RemoveFailed));
        assert!(matches!(fail_net.request_bt_remove("kbd".into()), Some(Cmd::BtRemove(_, 2))));

        // Bluetooth off blocks removal requests and drops stale work cleanly.
        let mut off_net = Net { bluetooth: Some(false), devices: vec![headset(false)], ..Default::default() };
        assert!(off_net.request_bt_remove("buds".into()).is_none());
        let mut turning_off = Net { bluetooth: Some(true), devices: vec![headset(false)], ..Default::default() };
        assert!(turning_off.request_bt_remove("buds".into()).is_some());
        let _ = turning_off.request_bt_power(false);
        turning_off.refresh_bt(vec![headset(false)]);
        assert!(turning_off.devices.is_empty());
        assert!(!turning_off.finish_bt_remove("buds", 1, false));
    }
}
