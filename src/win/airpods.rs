//! Listens for AirPods' battery adverts (`crate::airpods`)
//! with a passive Bluetooth LE watcher. Windows itself filters the adverts
//! to Apple's proximity-pairing ones, so other devices never wake us; ours
//! arrive about once a second while AirPods are out of their case and
//! nearby, and only a changed level reaches the UI thread.

use super::util::{data_dir, post_box, WM_APP_AIRPODS};
use crate::airpods::{self, Picker, State};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use windows::Devices::Bluetooth::Advertisement::*;
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::{DataReader, DataWriter};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

/// What the UI thread gets: the state when it changed, and a line to log.
pub struct Update {
    pub state: Option<State>,
    pub log: Option<String>,
}

fn file() -> std::path::PathBuf {
    data_dir().join("nimblebar-airpods.txt")
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Start listening, once: for the battery, or for the Bluetooth recovery.
pub fn start() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let _ = std::thread::Builder::new().name("airpods".into()).stack_size(256 * 1024).spawn(|| {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        // The last levels from before a restart, the case's above all.
        let mut state = std::fs::read_to_string(file()).map(|t| State::parse(&t)).unwrap_or_default();
        if state.model != 0 {
            post_box(WM_APP_AIRPODS, Update { state: Some(state.clone()), log: None });
        }
        let (tx, rx) = mpsc::channel::<(i16, Vec<u8>)>();
        let watcher = match watch(tx) {
            Ok(w) => w,
            Err(e) => {
                post_box(
                    WM_APP_AIRPODS,
                    Update { state: None, log: Some(format!("AirPods: Bluetooth LE watcher didn't start: {e}")) },
                );
                return;
            }
        };
        post_box(WM_APP_AIRPODS, Update { state: None, log: Some("AirPods: listening for battery adverts".into()) });
        let mut picker = Picker::default();
        let mut logged: Vec<(u16, bool)> = Vec::new();
        for (rssi, data) in rx {
            let Some(a) = airpods::parse(&data) else { continue };
            super::rescue::heard(&a, rssi);
            let took = picker.accept(a.model, rssi);
            // One log line per model and verdict, to tune the picker.
            let mut log = None;
            if logged.len() < 12 && !logged.contains(&(a.model, took)) {
                logged.push((a.model, took));
                log = Some(format!(
                    "AirPods: {} {:04x} at {rssi} dBm, {} (left {:?}, right {:?}, case {:?})",
                    airpods::model_name(a.model).unwrap_or("?"),
                    a.model,
                    if took { "taken" } else { "ignored, someone else's or too far" },
                    a.left,
                    a.right,
                    a.case
                ));
            }
            let changed = took && state.update(&a, now());
            if changed {
                let _ = crate::files::write_swapped(file(), state.format());
            }
            if changed || log.is_some() {
                post_box(WM_APP_AIRPODS, Update { state: changed.then(|| state.clone()), log });
            }
        }
        let _ = watcher.Stop();
    });
}

fn watch(tx: mpsc::Sender<(i16, Vec<u8>)>) -> windows::core::Result<BluetoothLEAdvertisementWatcher> {
    let w = BluetoothLEAdvertisementWatcher::new()?;
    w.SetScanningMode(BluetoothLEScanningMode::Passive)?;
    // Only Apple's proximity-pairing adverts: manufacturer data (type 0xFF)
    // starting 4C 00 07, Apple's id (little-endian) then the advert type.
    let pattern = BluetoothLEAdvertisementBytePattern::new()?;
    pattern.SetDataType(0xFF)?;
    pattern.SetOffset(0)?;
    let dw = DataWriter::new()?;
    dw.WriteBytes(&[0x4C, 0x00, airpods::TYPE_PROXIMITY])?;
    pattern.SetData(&dw.DetachBuffer()?)?;
    w.AdvertisementFilter()?.BytePatterns()?.Append(&pattern)?;
    w.Received(&TypedEventHandler::new(
        move |_, args: windows::core::Ref<BluetoothLEAdvertisementReceivedEventArgs>| {
            let args = args.ok()?;
            let rssi = args.RawSignalStrengthInDBm()?;
            for m in args.Advertisement()?.ManufacturerData()? {
                if m.CompanyId()? != airpods::APPLE {
                    continue;
                }
                let buf = m.Data()?;
                let reader = DataReader::FromBuffer(&buf)?;
                let mut bytes = vec![0u8; reader.UnconsumedBufferLength()? as usize];
                reader.ReadBytes(&mut bytes)?;
                let _ = tx.send((rssi, bytes));
            }
            Ok(())
        },
    ))?;
    w.Start()?;
    Ok(w)
}
