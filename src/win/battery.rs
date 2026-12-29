//! Battery levels Windows knows for wireless devices, read on a worker
//! from the device property Windows' own
//! Bluetooth settings page shows: `{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2`,
//! a byte from 0 to 100, set on Bluetooth device nodes that report a level.
//! Razer mice on their USB receiver don't report to Windows, so the same
//! scan asks them directly over HID (`crate::razer`).
//!
//! Beyond those, `nimblebar-devices.txt` adds or hides devices, and battery
//! scripts (`[battery_scripts]`) report anything else (`crate::devices`).
//!
//! No timer of its own: the bar asks for a scan at start and on every fifth
//! clock tick (about every five minutes), so it adds no wake-ups.

use super::util::{post_box, WM_APP_BATTERY};
use crate::battery::Raw;
use crate::{devices, razer};
use std::sync::mpsc::{self, Sender};
use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_FriendlyName, DEVPROPTYPE, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_STRING,
};
use windows::Win32::Foundation::{CloseHandle, DEVPROPKEY, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};

const DEVPKEY_BLUETOOTH_BATTERY: DEVPROPKEY =
    DEVPROPKEY { fmtid: windows::core::GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };

#[derive(Clone)]
pub struct Handle {
    tx: Sender<()>,
}

impl Handle {
    pub fn scan(&self) {
        let _ = self.tx.send(());
    }
}

pub fn start(scripts: Vec<String>) -> Handle {
    let (tx, rx) = mpsc::channel::<()>();
    let _ = std::thread::Builder::new().name("battery".into()).stack_size(256 * 1024).spawn(move || {
        let mut found: Vec<(u16, u8)> = Vec::new();
        let mut warned = String::new();
        while rx.recv().is_ok() {
            // Scans asked for while one ran collapse into one.
            while rx.try_recv().is_ok() {}
            // Read each time, so an edit counts at the next scan.
            let text = std::fs::read_to_string(super::util::settings_dir().join(devices::FILE)).unwrap_or_default();
            let (list, warn) = devices::List::parse(&text);
            let warn = warn.join("; ");
            if warn != warned {
                if !warn.is_empty() {
                    log(&warn);
                }
                warned = warn;
            }
            let mut all = read();
            all.extend(read_razer(&list, &mut found));
            for s in &scripts {
                all.extend(run_script(s));
            }
            all.retain(|r| !list.hidden(&r.name));
            post_box(WM_APP_BATTERY, all);
        }
    });
    Handle { tx }
}

fn log(msg: &str) {
    if let Some(l) = super::util::LOG.get() {
        l.info(format!("battery: {msg}"));
    }
}

/// Run one battery script and read what it printed (`win::command`): 10
/// seconds, then it's stopped with everything it started.
fn run_script(line: &str) -> Vec<Raw> {
    match super::command::run(line, 10_000, &[]) {
        Err(e) => {
            log(&format!("couldn't start script `{line}`: {e}"));
            Vec::new()
        }
        Ok(o) if o.code.is_none() => {
            log(&format!("script `{line}` took over 10 s and was stopped"));
            Vec::new()
        }
        Ok(o) => {
            let readings = devices::script_output(&o.output);
            if readings.is_empty() {
                log(&format!("script `{line}` printed no `Name: 42` lines"));
            }
            readings
        }
    }
}

/// Every present device node that has a battery level.
fn read() -> Vec<Raw> {
    let mut out = Vec::new();
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_ALLCLASSES | DIGCF_PRESENT) else {
            return out;
        };
        let mut i = 0;
        loop {
            let mut dev =
                SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, i, &mut dev).is_err() {
                break;
            }
            i += 1;
            let mut ty = DEVPROPTYPE::default();
            let mut level = [0u8; 1];
            let got =
                SetupDiGetDevicePropertyW(set, &dev, &DEVPKEY_BLUETOOTH_BATTERY, &mut ty, Some(&mut level), None, 0);
            if got.is_err() || ty != DEVPROP_TYPE_BYTE {
                continue;
            }
            let mut name = [0u8; 512];
            let mut ty = DEVPROPTYPE::default();
            let mut need = 0u32;
            let name = if SetupDiGetDevicePropertyW(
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
                super::util::from_wide(&words)
            } else {
                String::new()
            };
            out.push(Raw { name, level: level[0], ..Default::default() });
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}

/// Battery and charging of every Razer device whose receiver or cable is
/// plugged in. Works with or without Synapse running. Models listed in
/// `razer::DEVICES` or the device file use their transaction id; any other
/// is asked with the usual ones, and the one that answers is remembered in
/// `found`. A wired-only device answers "not supported" and is left out,
/// and so is a level of 0, which no device that's on would report.
fn read_razer(list: &devices::List, found: &mut Vec<(u16, u8)>) -> Vec<Raw> {
    let mut out = Vec::new();
    let mut done: Vec<u16> = Vec::new();
    for path in hid_paths() {
        let Some(pid) = razer::pid_in_path(&path) else { continue };
        let Some(dev) = list.razer(pid) else { continue };
        if done.contains(&pid) {
            continue;
        }
        let known = found.iter().find(|(p, _)| *p == pid).map(|(_, t)| *t);
        let tries: Vec<u8> = match dev.transaction.or(known) {
            Some(t) => vec![t],
            None => devices::RAZER_TRANSACTIONS.to_vec(),
        };
        for t in tries {
            if let Some((level, charging, product)) = unsafe { query(&path, t) } {
                if level == 0 && dev.transaction.is_none() {
                    break;
                }
                done.push(pid);
                if known.is_none() && dev.transaction.is_none() {
                    found.push((pid, t));
                    log(&format!("Razer device {pid:04X} ({product}) answers to transaction id {t:02X}"));
                }
                let name = dev
                    .name
                    .clone()
                    .filter(|n| !n.is_empty())
                    .or_else(|| (!product.is_empty()).then_some(product))
                    .unwrap_or_else(|| format!("Razer {pid:04X}"));
                let kind = match crate::battery::kind_of(&name) {
                    crate::battery::Kind::Other => crate::battery::Kind::Mouse,
                    k => k,
                };
                out.push(Raw { name, level, charging, kind: Some(kind), ..Default::default() });
                break;
            }
        }
    }
    out
}

/// Every present HID interface's path.
fn hid_paths() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let guid = HidD_GetHidGuid();
        let Ok(set) = SetupDiGetClassDevsW(Some(&guid), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE)
        else {
            return out;
        };
        let mut i = 0;
        loop {
            let mut itf = SP_DEVICE_INTERFACE_DATA {
                cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInterfaces(set, None, &guid, i, &mut itf).is_err() {
                break;
            }
            i += 1;
            let mut need = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(set, &itf, None, 0, Some(&mut need), None);
            if !(8..=4096).contains(&need) {
                continue;
            }
            // u64s keep the buffer aligned for the detail struct.
            let mut buf = vec![0u64; (need as usize).div_ceil(8)];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &itf, Some(detail), need, None, None).is_err() {
                continue;
            }
            let start = std::ptr::addr_of!((*detail).DevicePath) as *const u16;
            let max = (need as usize - 4) / 2;
            // SAFETY: Windows filled `need` bytes, of which `cbSize` takes the first 4;
            // `buf` is at least that long and lives past this use.
            let words = std::slice::from_raw_parts(start, max);
            out.push(super::util::from_wide(words));
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}

/// Ask one Razer interface for its battery and charging state. Opened with
/// no access rights: Windows holds the mouse collection exclusively, but
/// feature reports still go through (checked on a Viper V3 Pro's receiver).
unsafe fn query(path: &str, transaction: u8) -> Option<(u8, bool, String)> {
    let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    let h = CreateFileW(
        PCWSTR(wide.as_ptr()),
        0,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        None,
        OPEN_EXISTING,
        FILE_FLAGS_AND_ATTRIBUTES(0),
        None,
    )
    .ok()?;
    let result = (|| {
        if feature_len(h)? != razer::FEATURE_LEN {
            return None;
        }
        let level = exchange(h, transaction, razer::CMD_BATTERY)?;
        // A missing charging answer only loses the bolt, not the level.
        let charging = exchange(h, transaction, razer::CMD_CHARGING).map(|c| c != 0).unwrap_or(false);
        let mut name = [0u16; 128];
        let product = if HidD_GetProductString(h, name.as_mut_ptr() as _, (name.len() * 2) as u32) {
            super::util::from_wide(&name)
        } else {
            String::new()
        };
        Some((razer::percent(level), charging, product.trim().to_string()))
    })();
    let _ = CloseHandle(h);
    result
}

unsafe fn feature_len(h: HANDLE) -> Option<usize> {
    let mut pre = PHIDP_PREPARSED_DATA::default();
    if !HidD_GetPreparsedData(h, &mut pre) {
        return None;
    }
    let mut caps = HIDP_CAPS::default();
    let ok = HidP_GetCaps(pre, &mut caps) == HIDP_STATUS_SUCCESS;
    let _ = HidD_FreePreparsedData(pre);
    ok.then_some(caps.FeatureReportByteLength as usize)
}

/// One request and its reply: set the feature report, give the receiver
/// 30 ms (the reply was always ready by then in testing), read it.
unsafe fn exchange(h: HANDLE, transaction: u8, cmd: u8) -> Option<u8> {
    let req = razer::request(transaction, cmd);
    if !HidD_SetFeature(h, req.as_ptr() as _, req.len() as u32) {
        return None;
    }
    for _ in 0..3 {
        std::thread::sleep(std::time::Duration::from_millis(30));
        let mut reply = [0u8; razer::FEATURE_LEN];
        if !HidD_GetFeature(h, reply.as_mut_ptr() as _, reply.len() as u32) {
            return None;
        }
        // Status 0x01 is "busy": wait and read again.
        if reply[1] == 0x01 {
            continue;
        }
        return razer::value(&reply, cmd);
    }
    None
}
