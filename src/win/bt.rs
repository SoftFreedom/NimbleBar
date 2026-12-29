//! Bluetooth audio devices for the Bluetooth panel: list paired headphones
//! and speakers, and connect or disconnect them.
//!
//! Windows has no public "connect this paired device" call. For audio
//! devices, the Bluetooth audio driver exposes a property set
//! (`KSPROPSETID_BtAudio`) whose one-shot reconnect and disconnect properties
//! do exactly what the Settings app's Connect button does; ToothTray and
//! similar tools use it. Each Bluetooth audio endpoint (enumerated by
//! `BTHENUM`/`BTHHFENUM`/`BTHLEDEVICE`) leads through its topology to the
//! driver's filter device, which takes the property.
//!
//! Other kinds of devices (mice, keyboards) can't be connected this way; the
//! panel's "Bluetooth settings" row covers them.

use super::util::{post_box, WM_APP_BT};
use std::sync::mpsc::{self, Receiver, Sender};
use windows::core::{implement, Interface, Result, GUID, PCWSTR};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::{
    IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0, KSPROPERTY_TYPE_GET,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::*;

const KSPROPSETID_BTAUDIO: GUID = GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d);
const KSPROPERTY_ONESHOT_RECONNECT: u32 = 0;
const KSPROPERTY_ONESHOT_DISCONNECT: u32 = 1;

pub(super) const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
pub(super) const PKEY_DEVICE_ENUMERATOR_NAME: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 24 };

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtDevice {
    /// The driver filter's device id: what connect/disconnect goes to.
    pub id: String,
    pub name: String,
    pub connected: bool,
    /// When Windows last had it connected (unix seconds; 0 when Windows
    /// doesn't say), for "used in the last month" in the switcher.
    pub last_connected: u64,
    /// Its Bluetooth address, 12 hex digits ("" if Windows doesn't say).
    pub address: String,
}

enum Cmd {
    Refresh,
    Set(String, bool),
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<Cmd>,
}

impl Handle {
    pub fn refresh(&self) {
        let _ = self.tx.send(Cmd::Refresh);
    }
    pub fn set_connected(&self, id: &str, connect: bool) {
        if !connect {
            // Asked for: the Bluetooth recovery mustn't undo it.
            super::rescue::user_disconnected();
        }
        let _ = self.tx.send(Cmd::Set(id.into(), connect));
    }
}

pub fn start() -> Handle {
    let (tx, rx) = mpsc::channel();
    let tx2 = tx.clone();
    let _ = std::thread::Builder::new().name("bluetooth".into()).stack_size(256 * 1024).spawn(move || worker(tx2, rx));
    Handle { tx }
}

#[implement(IMMNotificationClient)]
struct Changed(Sender<Cmd>);

impl IMMNotificationClient_Impl for Changed_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

pub(super) fn prop_string(
    store: &windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore,
    key: &PROPERTYKEY,
) -> Option<String> {
    unsafe {
        let v = store.GetValue(key).ok()?;
        let p = PropVariantToStringAlloc(&v).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// "Headphones (WH-1000XM4)" and "Headset (WH-1000XM4 Hands-Free AG Audio)"
/// → "WH-1000XM4".
pub fn device_name(endpoint_name: &str) -> String {
    let inner = match (endpoint_name.find('('), endpoint_name.rfind(')')) {
        (Some(a), Some(b)) if b > a + 1 => endpoint_name[a + 1..b].trim(),
        _ => endpoint_name.trim(),
    };
    let mut n = inner.to_string();
    for suffix in [" Hands-Free AG Audio", " Hands-Free", " Stereo", " AG Audio"] {
        if n.len() > suffix.len() && n.to_lowercase().ends_with(&suffix.to_lowercase()) {
            n.truncate(n.len() - suffix.len());
        }
    }
    n.trim().to_string()
}

fn scan(en: &IMMDeviceEnumerator) -> Vec<BtDevice> {
    let mut out: Vec<BtDevice> = Vec::new();
    unsafe {
        let mask = DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0 | DEVICE_STATE_NOTPRESENT.0);
        let Ok(list) = en.EnumAudioEndpoints(eAll, mask) else { return out };
        let n = list.GetCount().unwrap_or(0);
        for i in 0..n {
            let Ok(ep) = list.Item(i) else { continue };
            let Ok(store) = ep.OpenPropertyStore(STGM_READ) else { continue };
            let enumerator = prop_string(&store, &PKEY_DEVICE_ENUMERATOR_NAME).unwrap_or_default().to_uppercase();
            if !enumerator.starts_with("BTH") {
                continue;
            }
            let name = device_name(&prop_string(&store, &PKEY_DEVICE_FRIENDLY_NAME).unwrap_or_default());
            let active = ep.GetState().map(|s| s == DEVICE_STATE_ACTIVE).unwrap_or(false);
            let Ok(topo) = ep.Activate::<IDeviceTopology>(CLSCTX_ALL, None) else { continue };
            let Ok(conn) = topo.GetConnector(0) else { continue };
            let Ok(pid) = conn.GetDeviceIdConnectedTo() else { continue };
            let id = pid.to_string().unwrap_or_default();
            CoTaskMemFree(Some(pid.0 as *const _));
            if id.is_empty() {
                continue;
            }
            match out.iter_mut().find(|d| d.id == id) {
                Some(d) => d.connected |= active,
                None => out.push(BtDevice { id, name, connected: active, last_connected: 0, address: String::new() }),
            }
        }
    }
    // One entry per name: a headset's stereo and hands-free filters are one device.
    let mut merged: Vec<BtDevice> = Vec::new();
    for d in out {
        match merged.iter_mut().find(|m| m.name == d.name) {
            Some(m) => m.connected |= d.connected,
            None => merged.push(d),
        }
    }
    let nodes = bt_nodes();
    for d in &mut merged {
        for (_, t, a) in nodes.iter().filter(|(n, _, _)| n.eq_ignore_ascii_case(&d.name)) {
            d.last_connected = d.last_connected.max(*t);
            if d.address.is_empty() {
                d.address = a.clone();
            }
        }
    }
    merged.sort_by(|a, b| b.connected.cmp(&a.connected).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    merged
}

/// Bluetooth device nodes, present or not: (name, when last connected as
/// unix seconds or 0, address as 12 hex digits or ""), from
/// `DEVPKEY_Bluetooth_LastConnectedTime` and `DEVPKEY_Bluetooth_DeviceAddress`.
fn bt_nodes() -> Vec<(String, u64, String)> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows::Win32::Devices::Properties::{
        DEVPKEY_Device_FriendlyName, DEVPROPTYPE, DEVPROP_TYPE_FILETIME, DEVPROP_TYPE_STRING,
    };
    use windows::Win32::Foundation::DEVPROPKEY;
    const LAST_CONNECTED: DEVPROPKEY =
        DEVPROPKEY { fmtid: GUID::from_u128(0x2bd67d8b_8beb_48d5_87e0_6cda3428040a), pid: 11 };
    const ADDRESS: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x2bd67d8b_8beb_48d5_87e0_6cda3428040a), pid: 1 };
    let mut out = Vec::new();
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_ALLCLASSES) else { return out };
        let mut i = 0;
        loop {
            let mut dev =
                SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, i, &mut dev).is_err() {
                break;
            }
            i += 1;
            let string = |key: &DEVPROPKEY| {
                let mut buf = [0u8; 512];
                let mut need = 0u32;
                let mut ty = DEVPROPTYPE::default();
                (SetupDiGetDevicePropertyW(set, &dev, key, &mut ty, Some(&mut buf), Some(&mut need), 0).is_ok()
                    && ty == DEVPROP_TYPE_STRING)
                    .then(|| {
                        let words: Vec<u16> = buf[..(need as usize).min(buf.len())]
                            .chunks_exact(2)
                            .map(|c| u16::from_le_bytes([c[0], c[1]]))
                            .collect();
                        super::util::from_wide(&words)
                    })
            };
            let address = string(&ADDRESS)
                .map(|a| a.chars().filter(|c| c.is_ascii_hexdigit()).collect::<String>())
                .filter(|a| a.len() == 12);
            let mut ty = DEVPROPTYPE::default();
            let mut ft = [0u8; 8];
            let secs = if SetupDiGetDevicePropertyW(set, &dev, &LAST_CONNECTED, &mut ty, Some(&mut ft), None, 0).is_ok()
                && ty == DEVPROP_TYPE_FILETIME
            {
                (u64::from_le_bytes(ft) / 10_000_000).saturating_sub(11_644_473_600)
            } else {
                0
            };
            if secs == 0 && address.is_none() {
                continue;
            }
            let mut name = [0u8; 512];
            let mut need = 0u32;
            let mut ty = DEVPROPTYPE::default();
            if SetupDiGetDevicePropertyW(
                set,
                &dev,
                &DEVPKEY_Device_FriendlyName,
                &mut ty,
                Some(&mut name),
                Some(&mut need),
                0,
            )
            .is_ok()
                && ty == DEVPROP_TYPE_STRING
            {
                let words: Vec<u16> = name[..(need as usize).min(name.len())]
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                let n = super::util::from_wide(&words);
                if !n.is_empty() {
                    out.push((device_name(&n), secs, address.unwrap_or_default()));
                }
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}

/// A Bluetooth audio output, connected or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtOutput {
    /// The endpoint's id, as the default output is named by.
    pub endpoint: String,
    pub name: String,
    /// The driver filter's device id; it holds the maker's and model's ids.
    pub filter: String,
    pub active: bool,
}

/// The stereo outputs of the paired Bluetooth devices.
pub fn outputs(en: &IMMDeviceEnumerator) -> Vec<BtOutput> {
    let mut out = Vec::new();
    unsafe {
        let mask = DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0 | DEVICE_STATE_NOTPRESENT.0);
        let Ok(list) = en.EnumAudioEndpoints(eRender, mask) else { return out };
        for i in 0..list.GetCount().unwrap_or(0) {
            let Ok(ep) = list.Item(i) else { continue };
            let Ok(store) = ep.OpenPropertyStore(STGM_READ) else { continue };
            if !prop_string(&store, &PKEY_DEVICE_ENUMERATOR_NAME).unwrap_or_default().eq_ignore_ascii_case("BTHENUM") {
                continue;
            }
            let Ok(id) = ep.GetId() else { continue };
            let endpoint = id.to_string().unwrap_or_default();
            CoTaskMemFree(Some(id.0 as *const _));
            let Ok(topo) = ep.Activate::<IDeviceTopology>(CLSCTX_ALL, None) else { continue };
            let Ok(pid) = topo.GetConnector(0).and_then(|c| c.GetDeviceIdConnectedTo()) else { continue };
            let filter = pid.to_string().unwrap_or_default();
            CoTaskMemFree(Some(pid.0 as *const _));
            out.push(BtOutput {
                endpoint,
                name: device_name(&prop_string(&store, &PKEY_DEVICE_FRIENDLY_NAME).unwrap_or_default()),
                filter,
                active: ep.GetState().is_ok_and(|s| s == DEVICE_STATE_ACTIVE),
            });
        }
    }
    out
}

fn oneshot(en: &IMMDeviceEnumerator, id: &str, all: &[BtDevice], connect: bool) {
    if let Some(d) = all.iter().find(|d| d.id == id) {
        connect_named(en, &d.name, connect);
    }
}

/// Connect or disconnect the device called `wanted`: every filter of it
/// (stereo and hands-free) gets the call.
pub fn connect_named(en: &IMMDeviceEnumerator, wanted: &str, connect: bool) {
    unsafe {
        let mask = DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0 | DEVICE_STATE_NOTPRESENT.0);
        let Ok(list) = en.EnumAudioEndpoints(eAll, mask) else { return };
        let mut done: Vec<String> = Vec::new();
        for i in 0..list.GetCount().unwrap_or(0) {
            let Ok(ep) = list.Item(i) else { continue };
            let Ok(store) = ep.OpenPropertyStore(STGM_READ) else { continue };
            let name = device_name(&prop_string(&store, &PKEY_DEVICE_FRIENDLY_NAME).unwrap_or_default());
            if name != wanted {
                continue;
            }
            let Ok(topo) = ep.Activate::<IDeviceTopology>(CLSCTX_ALL, None) else { continue };
            let Ok(conn) = topo.GetConnector(0) else { continue };
            let Ok(pid) = conn.GetDeviceIdConnectedTo() else { continue };
            let id = pid.to_string().unwrap_or_default();
            CoTaskMemFree(Some(pid.0 as *const _));
            if done.contains(&id) {
                continue;
            }
            done.push(id.clone());
            let w: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
            let Ok(filter) = en.GetDevice(PCWSTR(w.as_ptr())) else { continue };
            let Ok(ks) = filter.Activate::<IKsControl>(CLSCTX_ALL, None) else { continue };
            let prop = KSIDENTIFIER {
                Anonymous: KSIDENTIFIER_0 {
                    Anonymous: KSIDENTIFIER_0_0 {
                        Set: KSPROPSETID_BTAUDIO,
                        Id: if connect { KSPROPERTY_ONESHOT_RECONNECT } else { KSPROPERTY_ONESHOT_DISCONNECT },
                        Flags: KSPROPERTY_TYPE_GET,
                    },
                },
            };
            let mut returned = 0u32;
            let _ = ks.KsProperty(
                &prop,
                std::mem::size_of::<KSIDENTIFIER>() as u32,
                std::ptr::null_mut(),
                0,
                &mut returned,
            );
        }
    }
}

fn worker(tx: Sender<Cmd>, rx: Receiver<Cmd>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Ok(en) = (unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) }) else {
        return;
    };
    let cb: IMMNotificationClient = Changed(tx).into();
    unsafe {
        let _ = en.RegisterEndpointNotificationCallback(&cb);
    }
    let mut last = scan(&en);
    post_box(WM_APP_BT, last.clone());
    for first in rx.iter() {
        let mut cmds = vec![first];
        while let Ok(c) = rx.try_recv() {
            cmds.push(c);
        }
        for c in cmds {
            if let Cmd::Set(id, connect) = c {
                oneshot(&en, &id, &last, connect);
            }
        }
        let now = scan(&en);
        if now != last {
            last = now.clone();
            post_box(WM_APP_BT, now);
        }
    }
    let _ = cb.cast::<windows::core::IUnknown>();
}

#[cfg(test)]
mod tests {
    use super::device_name;

    #[test]
    fn names() {
        assert_eq!(device_name("Headphones (WH-1000XM4)"), "WH-1000XM4");
        assert_eq!(device_name("Headset (WH-1000XM4 Hands-Free AG Audio)"), "WH-1000XM4");
        assert_eq!(device_name("Headphones (Jabra Evolve 65 Stereo)"), "Jabra Evolve 65");
        assert_eq!(device_name("Speakers"), "Speakers");
    }
}
