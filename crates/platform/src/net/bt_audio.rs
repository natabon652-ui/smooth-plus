//! One-shot Bluetooth profile requests. Never change the default audio routes.
use super::Bluetooth;
use windows::core::*;
use windows::Win32::Devices::Properties::{DEVPKEY_Device_ContainerId, DEVPKEY_Device_InstanceId};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::*;
use windows::Win32::System::Com::{StructuredStorage::PropVariantToGUID, *};

pub(crate) fn container(id: Option<GUID>) -> String {
    id.filter(|g| *g != GUID::zeroed()).map(|g| format!("{g:?}")).unwrap_or_default()
}

// The adapter can expose either a device interface path or a PnP instance id.
// Check the enumerator, never a substring of the product or friendly name.
fn bluetooth_bus(path: &str) -> bool {
    let path = path.strip_prefix("{2}.").unwrap_or(path);
    let path = path.strip_prefix(r"\\?\").or_else(|| path.strip_prefix(r"\??\")).unwrap_or(path);
    let Some((bus, _)) = path.split_once(['#', '\\']) else { return false };
    matches!(bus.to_ascii_uppercase().as_str(), "BTHENUM" | "BTHHFENUM" | "BTHA2DP" | "BTHLEDEVICE" | "BTHLE")
}

struct Filter {
    container: String,
    path: String,
    active: bool,
}

fn matches_container(ids: &[&str], id: &str) -> bool {
    !id.is_empty() && ids.contains(&id)
}

fn endpoint(d: &IMMDevice, ids: &[&str], e: &IMMDeviceEnumerator) -> Result<Option<Filter>> {
    unsafe {
        let k = DEVPKEY_Device_ContainerId;
        let v = d.OpenPropertyStore(STGM_READ)?.GetValue(&PROPERTYKEY { fmtid: k.fmtid, pid: k.pid })?;
        let id = container(Some(PropVariantToGUID(&v)?));
        if !matches_container(ids, &id) {
            return Ok(None);
        }
        let topology: IDeviceTopology = d.Activate(CLSCTX_ALL, None)?;
        let path = crate::util::take(topology.GetConnector(0)?.GetDeviceIdConnectedTo()?);
        if path.is_empty() {
            return Ok(None);
        }
        if !bluetooth_bus(&path) {
            let filter = e.GetDevice(&HSTRING::from(&path))?;
            let k = DEVPKEY_Device_InstanceId;
            let instance = filter.OpenPropertyStore(STGM_READ)?.GetValue(&PROPERTYKEY { fmtid: k.fmtid, pid: k.pid })?;
            if !bluetooth_bus(&instance.to_string()) {
                return Ok(None);
            }
        }
        Ok(Some(Filter { container: id, path, active: d.GetState()? == DEVICE_STATE_ACTIVE }))
    }
}

fn add_filter(out: &mut Vec<Filter>, f: Filter) {
    // Hands-Free render and capture often share a single filter.
    if let Some(old) = out.iter_mut().find(|o| o.path.eq_ignore_ascii_case(&f.path)) {
        old.active |= f.active;
    } else {
        out.push(f);
    }
}

fn filters(ids: &[&str]) -> Result<(IMMDeviceEnumerator, Vec<Filter>)> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let list = e.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0))?;
        let mut out: Vec<Filter> = Vec::new();
        for i in 0..list.GetCount()? {
            let Ok(Some(f)) = list.Item(i).and_then(|d| endpoint(&d, ids, &e)) else { continue };
            add_filter(&mut out, f);
        }
        Ok((e, out))
    }
}

pub(super) fn mark(devices: &mut [Bluetooth]) {
    let ids: Vec<_> = devices.iter().map(|d| d.id.as_str()).filter(|id| !id.is_empty()).collect();
    if ids.is_empty() {
        return;
    }
    let Ok((_, found)) = filters(&ids) else { return };
    mark_audio(devices, &found);
}

fn mark_audio(devices: &mut [Bluetooth], found: &[Filter]) {
    for d in devices {
        // A companion LE connection may stay up after both audio profiles close.
        let mut audio = found.iter().filter(|f| !d.id.is_empty() && f.container == d.id);
        if let Some(first) = audio.next() {
            d.connected = first.active || audio.any(|f| f.active);
            d.audio = true;
        }
    }
}

pub(super) fn request(id: &str, connect: bool) -> bool {
    // Enumerate again on this COM thread, even if a recent scan saw the device.
    let Ok((e, found)) = filters(&[id]) else { return false };
    let op = if connect { KSPROPERTY_ONESHOT_RECONNECT } else { KSPROPERTY_ONESHOT_DISCONNECT };
    let mut prop = KSIDENTIFIER::default();
    prop.Anonymous.Anonymous = KSIDENTIFIER_0_0 { Set: KSPROPSETID_BtAudio, Id: op.0 as u32, Flags: KSPROPERTY_TYPE_GET };
    let mut accepted = false;
    for f in found {
        unsafe {
            let Ok(filter) = e.GetDevice(&HSTRING::from(f.path)) else { continue };
            let Ok(ks) = filter.Activate::<IKsControl>(CLSCTX_ALL, None) else { continue };
            let mut returned = 0;
            accepted |= ks.KsProperty(&prop, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut returned).is_ok();
        }
    }
    accepted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_matching_container_can_control_audio() {
        let buds = |id: &str| Bluetooth { id: id.into(), name: "Buds".into(), ..Default::default() };
        let mut devices = [buds("one"), buds("two"), buds("")];
        let mut found = vec![];
        let mut add = |path: &str, active| add_filter(&mut found, Filter { container: "two".into(), path: path.into(), active });
        add(r"\\?\BTHENUM#a2dp", false);
        add(r"\\?\BTHHFENUM#hands-free", false);
        add(r"\\?\bthhfenum#hands-free", true);
        assert_eq!(found.len(), 2);
        mark_audio(&mut devices, &found);
        assert!(!devices[0].audio && devices[1].audio && devices[1].connected && !devices[2].audio);
        assert!(!matches_container(&[""], &container(None)));
        assert!(!matches_container(&[""], &container(Some(GUID::zeroed()))));
        assert!(!matches_container(&["one"], "two"));
    }

    #[test]
    fn only_bluetooth_filters_are_eligible() {
        assert!(bluetooth_bus(r"{2}.\\?\bthenum#profile"));
        assert!(bluetooth_bus(r"\\?\BTHHFENUM#profile"));
        assert!(bluetooth_bus(r"BTHENUM\profile"));
        assert!(!bluetooth_bus(r"\\?\USB#BTHENUM#profile"));
        assert!(!bluetooth_bus(r"SWD\MMDEVAPI\BTHHFENUM"));
        assert!(!bluetooth_bus(""));
    }
}
