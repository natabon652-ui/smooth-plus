//! Volume, outputs, per-app volume, and the live levels behind the music animation.
#![allow(non_snake_case)] // for `IPolicyConfig`, whose names are not ours
use crate::util::{process_path, take};
use crate::Post;
use smooth_core::tasks::AudioApp;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Devices::Properties::{DEVPKEY_Device_ContainerId, DEVPKEY_Device_FriendlyName, DEVPKEY_Device_InstanceId};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{StructuredStorage::PropVariantToGUID, *};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioRole {
    Stereo,
    #[default]
    Other,
    HandsFree,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub headphones: bool,
    pub container: String,
    pub role: AudioRole,
}

fn role_rank(role: AudioRole) -> u8 {
    match role {
        AudioRole::Stereo => 0,
        AudioRole::Other => 1,
        AudioRole::HandsFree => 2,
    }
}

fn strip_bus_prefix(s: &str) -> &str {
    let s = s.strip_prefix("{2}.").unwrap_or(s);
    s.strip_prefix(r"\\?\").or_else(|| s.strip_prefix(r"\??\")).unwrap_or(s)
}

fn bus_enumerator(s: &str) -> &str {
    let s = strip_bus_prefix(s);
    s.split(['#', '\\']).next().unwrap_or("")
}

pub(crate) fn classify_bt_audio_role(path: &str, instance: &str, form_factor: u32) -> AudioRole {
    for raw in [path, instance] {
        let bus = bus_enumerator(raw).to_ascii_uppercase();
        if bus == "BTHHFENUM" {
            return AudioRole::HandsFree;
        }
        let low = raw.to_ascii_lowercase();
        if low.contains("bthhfpaudio")
            || low.contains("{0000111e-")
            || low.contains("{0000111f-")
            || low.contains("{00001108-")
            || low.contains("{00001112-")
        {
            return AudioRole::HandsFree;
        }
        if matches!(bus.as_str(), "BTHA2DP" | "BTHLEDEVICE" | "BTHLE")
            || low.contains("{0000110b-")
            || low.contains("{0000110a-")
            || low.contains("{0000110d-")
        {
            return AudioRole::Stereo;
        }
    }
    match form_factor as i32 {
        5 | 6 => AudioRole::HandsFree,
        1..=3 => AudioRole::Stereo,
        _ => AudioRole::Other,
    }
}

/// Picks the best active render endpoint matching a Bluetooth container id.
/// Prefers stereo (A2DP) over other endpoints and Hands-Free, never matches by name.
pub fn bt_endpoint<'a>(devices: &'a [Device], container: &str) -> Option<&'a Device> {
    choose_bt_endpoint(devices.iter().map(|d| (true, true, d)), container)
}

fn choose_bt_endpoint<'a>(
    endpoints: impl IntoIterator<Item = (bool, bool, &'a Device)>,
    container: &str,
) -> Option<&'a Device> {
    if container.is_empty() {
        return None;
    }
    endpoints
        .into_iter()
        .filter(|(render, active, d)| {
            *render && *active && !d.container.is_empty() && d.container.eq_ignore_ascii_case(container)
        })
        .map(|(_, _, d)| d)
        .min_by_key(|d| role_rank(d.role))
}

unsafe fn endpoint_bus_ids(d: &IMMDevice, e: &IMMDeviceEnumerator) -> (String, String) {
    unsafe {
        let Ok(topology) = d.Activate::<IDeviceTopology>(CLSCTX_ALL, None) else {
            return (String::new(), String::new());
        };
        let path = topology
            .GetConnector(0)
            .and_then(|c| c.GetDeviceIdConnectedTo())
            .map(take)
            .unwrap_or_default();
        if path.is_empty() {
            return (String::new(), String::new());
        }
        let ik = DEVPKEY_Device_InstanceId;
        let instance = e
            .GetDevice(&HSTRING::from(&path))
            .and_then(|filter| filter.OpenPropertyStore(STGM_READ))
            .and_then(|store| store.GetValue(&PROPERTYKEY { fmtid: ik.fmtid, pid: ik.pid }))
            .map(|v| v.to_string())
            .unwrap_or_default();
        (path, instance)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    /// Program path, or empty for system sounds.
    pub exe: String,
    pub volume: f32,
    pub muted: bool,
    pub playing: bool,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Sound {
    pub volume: f32,
    pub muted: bool,
    /// Id of the output in use; empty when there is none.
    pub device: String,
    pub devices: Vec<Device>,
    pub sessions: Vec<Session>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Stepped {
    /// Bar app id whose audio sessions were adjusted.
    pub id: String,
    pub volume: f32,
    pub muted: bool,
    pub seq: u64,
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    Volume(f32),
    /// Change by hundredths.
    Step(i32),
    ToggleMute,
    Device(String),
    Session(String, f32),
    SessionMute(String, bool),
    /// Change the volume of one app's audio sessions by hundredths.
    StepApp(AudioApp, i32, u64),
    /// Keep the per-app list fresh; only while someone is looking at it.
    Watch(bool),
}

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn a(&self) -> HRESULT;
    fn b(&self) -> HRESULT;
    fn c(&self) -> HRESULT;
    fn d(&self) -> HRESULT;
    fn e(&self) -> HRESULT;
    fn f(&self) -> HRESULT;
    fn g(&self) -> HRESULT;
    fn h(&self) -> HRESULT;
    fn i(&self) -> HRESULT;
    fn j(&self) -> HRESULT;
    fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}
const POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[implement(IAudioEndpointVolumeCallback, IMMNotificationClient)]
struct Listener(Sender<Cmd>);
impl IAudioEndpointVolumeCallback_Impl for Listener_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
}
impl IMMNotificationClient_Impl for Listener_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}
/// The outputs that belong to one and the same device.
fn shared_containers(devices: &[Device]) -> Vec<usize> {
    let same = |a: &Device, b: &Device| !a.container.is_empty() && a.container.eq_ignore_ascii_case(&b.container);
    (0..devices.len()).filter(|&i| devices.iter().enumerate().any(|(j, d)| i != j && same(&devices[i], d))).collect()
}
/// Asks for an output and looks whether it has really become the one in use. Asks once more if it has not.
fn switch_output(want: &str, mut ask: impl FnMut(), mut current: impl FnMut() -> String, mut wait: impl FnMut()) -> bool {
    for _ in 0..2 {
        ask();
        for _ in 0..5 {
            if current().eq_ignore_ascii_case(want) {
                return true;
            }
            wait();
        }
    }
    false
}
fn devices(e: &IMMDeviceEnumerator) -> Result<Vec<Device>> {
    unsafe {
        let c = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let (mut out, mut forms) = (vec![], vec![]);
        for i in 0..c.GetCount()? {
            let d = c.Item(i)?;
            let p = d.OpenPropertyStore(STGM_READ)?;
            let key = PROPERTYKEY { fmtid: DEVPKEY_Device_FriendlyName.fmtid, pid: DEVPKEY_Device_FriendlyName.pid };
            let ck = PROPERTYKEY { fmtid: DEVPKEY_Device_ContainerId.fmtid, pid: DEVPKEY_Device_ContainerId.pid };
            let form = p.GetValue(&PKEY_AudioEndpoint_FormFactor).ok().and_then(|v| u32::try_from(&v).ok()).unwrap_or(1);
            let container = p
                .GetValue(&ck)
                .ok()
                .and_then(|v| PropVariantToGUID(&v).ok())
                .map(|g| crate::net::bt_audio::container(Some(g)))
                .unwrap_or_default();
            forms.push((d.clone(), form));
            out.push(Device {
                id: take(d.GetId()?),
                name: p.GetValue(&key)?.to_string(),
                headphones: matches!(form as i32, 3 | 5),
                container,
                role: AudioRole::Other,
            });
        }
        // Asking the driver may take long while headphones come and go, so only when there is something to choose from.
        for i in shared_containers(&out) {
            let (d, form) = &forms[i];
            let (path, instance) = endpoint_bus_ids(d, e);
            out[i].role = classify_bt_audio_role(&path, &instance, *form);
        }
        Ok(out)
    }
}

type Control = (IAudioSessionControl2, ISimpleAudioVolume, String);
fn controls(d: &IMMDevice) -> Result<Vec<Control>> {
    unsafe {
        let m: IAudioSessionManager2 = d.Activate(CLSCTX_ALL, None)?;
        let l = m.GetSessionEnumerator()?;
        let mut out = vec![];
        for i in 0..l.GetCount()? {
            let c: IAudioSessionControl2 = l.GetSession(i)?.cast()?;
            if c.GetState()? == AudioSessionStateExpired {
                continue;
            }
            let exe = if c.IsSystemSoundsSession().0 == 0 { String::new() } else { c.GetProcessId().ok().and_then(process_path).unwrap_or_default() };
            if exe.is_empty() && c.IsSystemSoundsSession().0 != 0 {
                continue;
            }
            let v = c.cast()?;
            out.push((c, v, exe));
        }
        Ok(out)
    }
}
/// Read active capture sessions without opening a recording stream.
pub(crate) fn capturing() -> Result<Vec<String>> {
    unsafe {
        let devices = enumerator()?.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        let mut active = Vec::new();
        for i in 0..devices.GetCount()? {
            let d = devices.Item(i)?;
            let manager: IAudioSessionManager2 = d.Activate(CLSCTX_ALL, None)?;
            let list = manager.GetSessionEnumerator()?;
            for j in 0..list.GetCount()? {
                let c: IAudioSessionControl2 = list.GetSession(j)?.cast()?;
                if c.GetState()? == AudioSessionStateActive {
                    if let Some(exe) = c.GetProcessId().ok().and_then(process_path) {
                        active.push(exe.to_lowercase());
                    }
                }
            }
        }
        Ok(active)
    }
}

fn sessions(d: &IMMDevice) -> Vec<Session> {
    sessions_from(controls(d).unwrap_or_default())
}
fn sessions_from(list: Vec<Control>) -> Vec<Session> {
    let mut out: Vec<Session> = vec![];
    for (c, v, exe) in list {
        unsafe {
            let s = Session { exe, volume: v.GetMasterVolume().unwrap_or(1.0), muted: v.GetMute().is_ok_and(|m| m.as_bool()), playing: c.GetState().is_ok_and(|s| s == AudioSessionStateActive) };
            match out.iter_mut().find(|o| o.exe == s.exe) {
                Some(o) => o.playing |= s.playing,
                None => out.push(s),
            }
        }
    }
    out.sort_by_key(|s| (s.exe.is_empty(), !s.playing, s.exe.to_lowercase()));
    out
}

/// Keep the rows where they are for as long as the list is open: a program that falls silent, or that comes back
/// after another device was chosen, does not make all the others change places.
fn settle(list: &mut [Session], order: &mut Vec<String>) {
    for s in list.iter().filter(|s| !s.exe.is_empty()) {
        if !order.contains(&s.exe) {
            order.push(s.exe.clone());
        }
    }
    list.sort_by_key(|s| order.iter().position(|o| *o == s.exe).unwrap_or(usize::MAX));
}

fn step_volume(now: f32, was_muted: bool, steps: i32) -> (f32, bool) {
    let now = if now.is_finite() { now.clamp(0.0, 1.0) } else { 0.0 };
    let x = (((now * 100.0).round() + steps as f32) / 100.0).clamp(0.0, 1.0);
    let mute = if steps > 0 {
        x <= 0.001
    } else if steps < 0 {
        was_muted || x <= 0.001
    } else {
        was_muted
    };
    (x, mute)
}

fn coalesce(next: &mut Cmd, c: Cmd) -> Option<Cmd> {
    match (&*next, &c) {
        (_, Cmd::Refresh) => None,
        (Cmd::Refresh, _) | (Cmd::Volume(_), Cmd::Volume(_)) => {
            *next = c;
            None
        }
        (Cmd::Session(a, _), Cmd::Session(b, _)) if a == b => {
            *next = c;
            None
        }
        (Cmd::Step(a), Cmd::Step(b)) => {
            *next = Cmd::Step(a + b);
            None
        }
        (Cmd::StepApp(a, n, _), Cmd::StepApp(b, m, s)) if a.id == b.id => {
            *next = Cmd::StepApp(b.clone(), n + m, *s);
            None
        }
        _ => Some(c),
    }
}

/// Runs until the sender is dropped.
pub fn start(post: Post<Sound>, stepped: Post<Stepped>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("sound", move || unsafe {
        let Ok(e) = enumerator() else { return };
        let on_volume: IAudioEndpointVolumeCallback = Listener(own.clone()).into();
        let on_device: IMMNotificationClient = Listener(own.clone()).into();
        let _ = e.RegisterEndpointNotificationCallback(&on_device);
        let mut open: Option<(IMMDevice, IAudioEndpointVolume, String)> = None;
        let mut last = Sound::default();
        let (mut watch, mut first) = (false, true);
        // The order of the list while somebody looks at it.
        let mut order: Vec<String> = vec![];
        let mut next = Cmd::Refresh;
        // Taken from the queue, but not yet its turn.
        let mut kept = None;
        let mut tell = false;
        loop {
            let current = e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok();
            let id = current.as_ref().and_then(|d| d.GetId().ok()).map(take).unwrap_or_default();
            if open.as_ref().map_or("", |o| o.2.as_str()) != id {
                if let Some(o) = open.take() {
                    let _ = o.1.UnregisterControlChangeNotify(&on_volume);
                }
                if let Some(d) = current {
                    if let Ok(v) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                        let _ = v.RegisterControlChangeNotify(&on_volume);
                        open = Some((d, v, id.clone()));
                    }
                }
            }
            let mut fresh_sessions = None;
            if let Some((d, v, _)) = &open {
                match &next {
                    Cmd::Volume(x) => {
                        let _ = v.SetMasterVolumeLevelScalar(x.clamp(0.0, 1.0), std::ptr::null());
                        let _ = v.SetMute(*x <= 0.001, std::ptr::null());
                    }
                    Cmd::Step(n) => {
                        let now = v.GetMasterVolumeLevelScalar().unwrap_or(0.0);
                        let x = ((now * 100.0).round() + *n as f32) / 100.0;
                        let _ = v.SetMasterVolumeLevelScalar(x.clamp(0.0, 1.0), std::ptr::null());
                        let _ = v.SetMute(x <= 0.001, std::ptr::null());
                    }
                    Cmd::ToggleMute => {
                        let m = v.GetMute().is_ok_and(|m| m.as_bool());
                        let _ = v.SetMute(!m, std::ptr::null());
                    }
                    Cmd::Session(exe, x) => {
                        for (_, s, _) in controls(d).unwrap_or_default().iter().filter(|c| c.2 == *exe) {
                            let _ = s.SetMasterVolume(x.clamp(0.0, 1.0), std::ptr::null());
                            let _ = s.SetMute(false, std::ptr::null());
                        }
                    }
                    Cmd::SessionMute(exe, m) => {
                        for (_, s, _) in controls(d).unwrap_or_default().iter().filter(|c| c.2 == *exe) {
                            let _ = s.SetMute(*m, std::ptr::null());
                        }
                    }
                    Cmd::StepApp(target, n, seq) => {
                        let all = controls(d).unwrap_or_default();
                        let matched: Vec<_> = all.iter().filter(|c| target.matches(&c.2)).collect();
                        if let Some(first) = matched.iter().find(|c| c.0.GetState().is_ok_and(|s| s == AudioSessionStateActive)).or(matched.first()) {
                            let now = first.1.GetMasterVolume().unwrap_or(1.0);
                            let was_muted = first.1.GetMute().is_ok_and(|m| m.as_bool());
                            let (x, mute) = step_volume(now, was_muted, *n);
                            for (_, s, _) in &matched {
                                let _ = s.SetMasterVolume(x, std::ptr::null());
                                let _ = s.SetMute(mute, std::ptr::null());
                            }
                            stepped(Stepped { id: target.id.clone(), volume: x, muted: mute, seq: *seq });
                        }
                        fresh_sessions = Some(sessions_from(all));
                    }
                    _ => {}
                }
            }
            match &next {
                Cmd::Device(id) => {
                    if let Ok(p) = CoCreateInstance::<_, IPolicyConfig>(&POLICY, None, CLSCTX_ALL) {
                        let to = HSTRING::from(id);
                        let ask = || {
                            for role in [eConsole, eMultimedia, eCommunications] {
                                let _ = p.SetDefaultEndpoint(PCWSTR(to.as_ptr()), role).ok();
                            }
                        };
                        let current = || e.GetDefaultAudioEndpoint(eRender, eMultimedia).and_then(|d| d.GetId()).map(take).unwrap_or_default();
                        switch_output(id, ask, current, || std::thread::sleep(Duration::from_millis(20)));
                    }
                    // The panel shows the choice before Windows agrees: tell it what is true, even if nothing has changed.
                    tell = true;
                    next = Cmd::Refresh;
                    continue;
                }
                Cmd::Watch(w) => {
                    watch = *w;
                    order.clear();
                }
                _ => {}
            }
            let mut now = Sound { device: id, devices: devices(&e).unwrap_or_default(), ..Default::default() };
            if let Some((d, v, _)) = &open {
                now.volume = v.GetMasterVolumeLevelScalar().unwrap_or(0.0);
                now.muted = v.GetMute().is_ok_and(|m| m.as_bool());
                // The last ones are kept, so that a list that opens is not empty for a moment.
                now.sessions = match fresh_sessions {
                    Some(s) => s,
                    None if watch || first => sessions(d),
                    None => last.sessions.clone(),
                };
                if watch {
                    settle(&mut now.sessions, &mut order);
                }
            }
            first = false;
            if now != last || std::mem::take(&mut tell) {
                last = now.clone();
                post(now);
            }
            next = match kept.take() {
                Some(c) => c,
                None => match if watch { rx.recv_timeout(Duration::from_millis(900)) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) } {
                    Ok(c) => c,
                    Err(RecvTimeoutError::Timeout) => Cmd::Refresh,
                    Err(_) => break,
                },
            };
            // A dragged slider sends many values; only the latest matters.
            while let Ok(c) = rx.try_recv() {
                if let Some(other) = coalesce(&mut next, c) {
                    kept = Some(other);
                    break;
                }
            }
        }
        let _ = e.UnregisterEndpointNotificationCallback(&on_device);
    });
    tx
}
pub const BANDS: usize = 5;
static LISTENING: AtomicU32 = AtomicU32::new(0);

/// Listen to what is being played and report how loud each band is, about 30 times a second.
/// Only the loudness leaves this function; the sound itself is thrown away.
pub fn listen(post: Post<[f32; BANDS]>) {
    let me = LISTENING.fetch_add(1, Relaxed) + 1;
    crate::util::thread("levels", move || {
        while LISTENING.load(Relaxed) == me {
            // The output may change or vanish; start over with whatever is there.
            let _ = capture(me, &post);
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}
pub fn stop_listening() {
    LISTENING.fetch_add(1, Relaxed);
}

const N: usize = 1024;
fn capture(me: u32, post: &Post<[f32; BANDS]>) -> Result<()> {
    unsafe {
        let d = enumerator()?.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let c: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
        let f = c.GetMixFormat()?;
        let (channels, rate, bits) = ((*f).nChannels as usize, (*f).nSamplesPerSec as f32, (*f).wBitsPerSample);
        let r = c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, f, None);
        CoTaskMemFree(Some(f as _));
        r?;
        // The shared mix is always 32-bit float.
        if bits != 32 || channels == 0 {
            return Ok(());
        }
        let cap: IAudioCaptureClient = c.GetService()?;
        c.Start()?;
        let mut ring = vec![0f32; N];
        let mut at = 0;
        let mut out = [0f32; BANDS];
        let mut quiet = 0;
        while LISTENING.load(Relaxed) == me {
            std::thread::sleep(Duration::from_millis(33));
            let mut any = false;
            while cap.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                cap.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null();
                for i in 0..n as usize {
                    let s = if silent { 0.0 } else { (0..channels).map(|k| *(p as *const f32).add(i * channels + k)).sum::<f32>() / channels as f32 };
                    ring[at] = s;
                    at = (at + 1) % N;
                }
                any |= n > 0 && !silent;
                cap.ReleaseBuffer(n)?;
            }
            let now = if any { bands(&ring, at, rate) } else { [0.0; BANDS] };
            for (o, n) in out.iter_mut().zip(now) {
                // Up at once, down gently.
                *o = if n > *o { *o + (n - *o) * 0.65 } else { *o * 0.80 + n * 0.20 };
            }
            quiet = if out.iter().all(|v| *v < 0.01) { quiet + 1 } else { 0 };
            if quiet < 4 {
                post(out);
            }
        }
        c.Stop()
    }
}

/// Loudness of five bands, 0–1, from the last `N` samples.
fn bands(ring: &[f32], at: usize, rate: f32) -> [f32; BANDS] {
    let mut re: Vec<f32> = (0..N).map(|i| ring[(at + i) % N] * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos())).collect();
    let mut im = vec![0f32; N];
    fft(&mut re, &mut im);
    const EDGES: [f32; BANDS + 1] = [50.0, 160.0, 400.0, 1000.0, 3000.0, 10000.0];
    std::array::from_fn(|b| {
        let i = |hz: f32| ((hz * N as f32 / rate) as usize).clamp(1, N / 2 - 1);
        let (lo, hi) = (i(EDGES[b]), i(EDGES[b + 1]).max(i(EDGES[b]) + 1));
        let peak = (lo..hi).map(|k| re[k].hypot(im[k])).fold(0.0, f32::max) / (N as f32 / 4.0);
        // Music gets quieter towards the treble; lift it so that all bars dance.
        let db = 20.0 * (peak * (1.0 + b as f32 * 0.9)).max(1e-6).log10();
        ((db + 52.0) / 46.0).clamp(0.0, 1.0)
    })
}
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let (ws, wc) = (-std::f32::consts::TAU / len as f32).sin_cos();
        for s in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in s..s + len / 2 {
                let m = k + len / 2;
                let (tr, ti) = (re[m] * cr - im[m] * ci, re[m] * ci + im[m] * cr);
                (re[m], im[m]) = (re[k] - tr, im[k] - ti);
                re[k] += tr;
                im[k] += ti;
                (cr, ci) = (cr * wc - ci * ws, cr * ws + ci * wc);
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_open_list_keeps_its_order() {
        let row = |exe: &str| Session { exe: exe.into(), volume: 1.0, muted: false, playing: true };
        let names = |l: &[Session]| l.iter().map(|s| s.exe.clone()).collect::<Vec<_>>();
        let mut order = vec![];
        let mut list = vec![row("b"), row("c"), row("a"), row("")];
        settle(&mut list, &mut order);
        assert_eq!(names(&list), ["b", "c", "a", ""]);
        // Another device: one is gone, a new one came, the rest is reported in another order.
        let mut list = vec![row("a"), row("d"), row("b"), row("")];
        settle(&mut list, &mut order);
        assert_eq!(names(&list), ["b", "a", "d", ""]);
        // The one that was gone comes back where it was.
        let mut list = vec![row("a"), row("c"), row("b"), row("")];
        settle(&mut list, &mut order);
        assert_eq!(names(&list), ["b", "c", "a", ""]);
    }
    #[test]
    fn a_tone_lights_up_its_band() {
        for (hz, band) in [(90.0, 0), (250.0, 1), (700.0, 2), (2000.0, 3), (6000.0, 4)] {
            let ring: Vec<f32> = (0..N).map(|i| (std::f32::consts::TAU * hz * i as f32 / 48000.0).sin() * 0.5).collect();
            let b = bands(&ring, 0, 48000.0);
            let top = (0..BANDS).max_by(|x, y| b[*x].total_cmp(&b[*y])).unwrap();
            assert_eq!(top, band, "{hz} Hz: {b:?}");
        }
        assert_eq!(bands(&vec![0.0; N], 0, 48000.0), [0.0; BANDS]);
    }

    #[test]
    fn per_app_step_clamps_and_handles_mute() {
        assert_eq!(step_volume(0.50, false, 2), (0.52, false));
        assert_eq!(step_volume(0.50, false, -2), (0.48, false));
        assert_eq!(step_volume(0.02, false, -2), (0.0, true));
        assert_eq!(step_volume(0.0, true, 2), (0.02, false));
        assert_eq!(step_volume(0.50, true, 2), (0.52, false));
        assert_eq!(step_volume(1.0, true, 2), (1.0, false));
        assert_eq!(step_volume(0.50, true, -2), (0.48, true), "scrolling down never unmutes");
        assert_eq!(step_volume(1.0, false, 4), (1.0, false));
        assert_eq!(step_volume(0.0, true, -4), (0.0, true));
        assert_eq!(step_volume(0.50, true, 0), (0.50, true));
        assert_eq!(step_volume(f32::NAN, false, 2), (0.02, false));
    }

    #[test]
    fn app_steps_coalesce_only_for_the_same_app() {
        let app = |id: &str| AudioApp { id: id.into(), open_exes: vec![], target: String::new(), place: String::new() };
        let mut next = Cmd::StepApp(app("Spotify"), 2, 1);
        assert!(coalesce(&mut next, Cmd::StepApp(app("Spotify"), 4, 2)).is_none());
        assert!(matches!(&next, Cmd::StepApp(a, 6, 2) if a.id == "Spotify"));
        assert!(coalesce(&mut next, Cmd::Refresh).is_none());
        let other = coalesce(&mut next, Cmd::StepApp(app("Discord"), -2, 3));
        assert!(matches!(other, Some(Cmd::StepApp(a, -2, 3)) if a.id == "Discord"));
        assert!(matches!(&next, Cmd::StepApp(a, 6, 2) if a.id == "Spotify"));
    }

    #[test]
    fn an_output_is_checked_after_it_was_chosen() {
        use std::cell::Cell;
        let run = |works_at: u32| {
            let (asked, waits) = (Cell::new(0), Cell::new(0));
            let ok = switch_output("{B}", || asked.set(asked.get() + 1), || if asked.get() >= works_at { "{b}".into() } else { "{a}".into() }, || waits.set(waits.get() + 1));
            (ok, asked.get(), waits.get())
        };
        assert_eq!(run(1), (true, 1, 0));
        assert_eq!(run(2), (true, 2, 5), "asked once more");
        assert_eq!(run(9), (false, 2, 10), "gives up and does not hang");
    }
    #[test]
    fn only_outputs_of_one_device_are_told_apart() {
        let d = |c: &str| Device { container: c.into(), ..Default::default() };
        assert_eq!(shared_containers(&[d("a"), d("b"), d("A"), d(""), d("")]), [0, 2]);
        assert!(shared_containers(&[d("a"), d("b")]).is_empty());
    }
    #[test]
    fn bt_endpoint_picks_active_render_and_prefers_stereo_over_hands_free() {
        let ep = |id: &str, name: &str, container: &str, role| Device {
            id: id.into(),
            name: name.into(),
            headphones: true,
            container: container.into(),
            role,
        };
        let target = "{11111111-1111-1111-1111-111111111111}";
        let other = "{22222222-2222-2222-2222-222222222222}";

        // Capture endpoints are never chosen even if stereo/matching container, and same name with other container is ignored.
        let cap_only = [
            (false, true, ep("cap-hfp", "Sony XM5", target, AudioRole::HandsFree)),
            (false, true, ep("cap-a2dp", "Sony XM5", target, AudioRole::Stereo)),
            (true, true, ep("other-a2dp", "Sony XM5", other, AudioRole::Stereo)),
        ];
        assert_eq!(choose_bt_endpoint(cap_only.iter().map(|(r, a, d)| (*r, *a, d)), target), None);

        // Inactive (unplugged) stereo does not beat active hands-free.
        let unplugged_a2dp = [
            (true, false, ep("ren-a2dp", "Headphones", target, AudioRole::Stereo)),
            (true, true, ep("ren-hfp", "Headset", target, AudioRole::HandsFree)),
            (false, true, ep("cap-hfp", "Headset Mic", target, AudioRole::HandsFree)),
        ];
        assert_eq!(
            choose_bt_endpoint(unplugged_a2dp.iter().map(|(r, a, d)| (*r, *a, d)), target).map(|d| d.id.as_str()),
            Some("ren-hfp")
        );

        // When both active render HFP and A2DP exist, stereo (A2DP) wins even if HFP comes first.
        let hfp = ep("ren-hfp", "Headphones (AG Audio)", target, AudioRole::HandsFree);
        let generic = ep("ren-other", "Bluetooth Audio", target, AudioRole::Other);
        let a2dp = ep("ren-a2dp", "Speaker (Different Name)", target, AudioRole::Stereo);
        let capture = ep("cap-hfp", "Headset Microphone", target, AudioRole::HandsFree);
        let mixed = [
            (false, true, &capture),
            (true, true, &hfp),
            (true, true, &generic),
            (true, true, &a2dp),
        ];
        assert_eq!(choose_bt_endpoint(mixed, &target.to_ascii_uppercase()).map(|d| d.id.as_str()), Some("ren-a2dp"));

        // Public slice helper matches by container id only, ignoring friendly name and empty ids.
        let slice = [
            ep("other", "WH-1000XM5", other, AudioRole::Stereo),
            ep("hfp", "Hands-Free", target, AudioRole::HandsFree),
            ep("a2dp", "Stereo", target, AudioRole::Stereo),
        ];
        assert_eq!(bt_endpoint(&slice, target).map(|d| d.id.as_str()), Some("a2dp"));
        assert_eq!(bt_endpoint(&slice, ""), None);
        let wrong = [ep("hfp", "Same Name", other, AudioRole::Stereo)];
        assert_eq!(bt_endpoint(&wrong, target), None);

        // Bus classification prefers A2DP/HFP markers over form factor, and ignores device names.
        assert_eq!(
            classify_bt_audio_role(r"{2}.\\?\BTHHFENUM#BthHFPAudio#8&123", "", 3),
            AudioRole::HandsFree
        );
        assert_eq!(
            classify_bt_audio_role(r"{2}.\\?\BTHENUM#{0000110b-0000-1000-8000-00805f9b34fb}_VID&01#7&1", "", 5),
            AudioRole::Stereo
        );
        assert_eq!(
            classify_bt_audio_role("", r"BTHA2DP\0000110b\7&1", 5),
            AudioRole::Stereo
        );
    }
}
