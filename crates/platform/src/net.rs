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
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
    pub kind: smooth_core::devices::Kind,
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
    BluetoothPower(bool),
    Connect(String, Option<String>),
    /// See whether joining this network has worked; so many looks are left.
    Check(String, u8),
    Disconnect,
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
        paired()
    } else {
        vec![]
    }
}

fn paired() -> Vec<Bluetooth> {
    const CONNECTED: &HSTRING = h!("System.Devices.Aep.IsConnected");
    const CATEGORY: &HSTRING = h!("System.Devices.Aep.Category");
    const AEP_CONTAINER: &HSTRING = h!("System.Devices.Aep.ContainerId");
    const DEV_CONTAINER: &HSTRING = h!("System.Devices.ContainerId");
    const BATTERY: &HSTRING = h!("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2");
    let ask = |selector: Result<HSTRING>| -> Result<Vec<(Bluetooth, Option<GUID>)>> {
        let props: windows_collections::IIterable<HSTRING> = vec![CONNECTED.clone(), CATEGORY.clone(), AEP_CONTAINER.clone()].into();
        let all = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&selector?, &props)?.join()?;
        Ok(all
            .into_iter()
            .filter_map(|d| {
                let p = d.Properties().ok()?;
                let on = p.Lookup(CONNECTED).ok().and_then(|v| v.cast::<windows::Foundation::IReference<bool>>().ok()?.Value().ok()).unwrap_or(false);
                let name = d.Name().ok()?.to_string();
                let category = prop_strings(&p, CATEGORY);
                let container = prop_guid(&p, AEP_CONTAINER);
                let kind = smooth_core::devices::classify(&name, &category);
                Some((Bluetooth { name, connected: on, battery: None, kind }, container))
            })
            .collect())
    };
    let mut out = ask(BluetoothDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default();
    for (d, cid) in ask(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default() {
        match out.iter_mut().find(|(o, _)| o.name == d.name) {
            Some((o, ocid)) => {
                o.connected |= d.connected;
                if o.kind == smooth_core::devices::Kind::Other && d.kind != smooth_core::devices::Kind::Other {
                    o.kind = d.kind;
                }
                if ocid.is_none() {
                    *ocid = cid;
                }
            }
            None => out.push((d, cid)),
        }
    }
    // Battery levels hang on a driver-level device with the same container id or a similar name.
    if out.iter().any(|(d, _)| d.connected) {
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
            let pos = cid
                .and_then(|c| out.iter().position(|(d, oc)| d.connected && *oc == Some(c)))
                .or_else(|| out.iter().position(|(d, _)| d.connected && name.starts_with(&d.name)));
            if let Some(i) = pos {
                out[i].0.battery = Some(v.min(100));
            }
        }
    }
    let mut out: Vec<Bluetooth> = out.into_iter().map(|(d, _)| d).filter(|d| !d.name.is_empty()).collect();
    out.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
    out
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
        let mut cmd = Cmd::Refresh;
        loop {
            let scan = matches!(cmd, Cmd::Scan);
            let scan_wifi = matches!(cmd, Cmd::ScanWifi);
            let mut read_wifi = false;
            match cmd {
                Cmd::WifiPower(on) => {
                    if !on {
                        tracker.cancel();
                        net.scanning = false;
                    }
                    power(RadioKind::WiFi, on);
                }
                Cmd::BluetoothPower(on) => power(RadioKind::Bluetooth, on),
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
            (net.wifi, net.bluetooth) = (on(RadioKind::WiFi), on(RadioKind::Bluetooth));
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
                net.devices = if net.bluetooth == Some(true) { paired() } else { vec![] };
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
            cmd = match rx.recv() {
                Ok(c) => c,
                Err(_) => break,
            };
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
}
