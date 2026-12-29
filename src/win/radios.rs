//! Wi-Fi and Bluetooth on/off through
//! `Windows.Devices.Radios`, on a worker thread (its calls are async and may
//! block). An unpackaged desktop app may be refused access. If so, the log
//! says so and the radio buttons stay hidden. Switching Wi-Fi through the
//! Native Wi-Fi API instead would be the next step; it isn't built.

use super::util::{post_box, WM_APP_RADIO};
use crate::log::Logger;
use std::sync::mpsc::{self, Receiver, Sender};
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Foundation::TypedEventHandler;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Wifi,
    Bluetooth,
}

/// `None` = no such radio (or no access); `Some(on)` otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Radios {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
}

impl Radios {
    pub fn get(&self, w: Which) -> Option<bool> {
        match w {
            Which::Wifi => self.wifi,
            Which::Bluetooth => self.bluetooth,
        }
    }

    pub fn present(&self) -> (bool, bool) {
        (self.wifi.is_some(), self.bluetooth.is_some())
    }
}

enum Cmd {
    Toggle(Which),
    Refresh,
}

pub struct Handle {
    tx: Sender<Cmd>,
}

impl Handle {
    pub fn toggle(&self, w: Which) {
        let _ = self.tx.send(Cmd::Toggle(w));
    }
}

pub fn start(log: Logger) -> Handle {
    let (tx, rx) = mpsc::channel();
    let tx2 = tx.clone();
    let _ = std::thread::Builder::new().name("radios".into()).stack_size(256 * 1024).spawn(move || {
        if let Err(e) = worker(tx2, rx) {
            log.error(format!("Wi-Fi/Bluetooth control unavailable: {e}"));
        }
    });
    Handle { tx }
}

fn kind(r: &Radio) -> Option<Which> {
    match r.Kind().ok()? {
        RadioKind::WiFi => Some(Which::Wifi),
        RadioKind::Bluetooth => Some(Which::Bluetooth),
        _ => None,
    }
}

fn snapshot(radios: &[(Which, Radio)]) -> Radios {
    let mut s = Radios::default();
    for (w, r) in radios {
        let on = r.State().map(|st| st == RadioState::On).unwrap_or(false);
        match w {
            Which::Wifi => s.wifi = Some(s.wifi.unwrap_or(false) || on),
            Which::Bluetooth => s.bluetooth = Some(s.bluetooth.unwrap_or(false) || on),
        }
    }
    s
}

fn worker(tx: Sender<Cmd>, rx: Receiver<Cmd>) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let access = Radio::RequestAccessAsync()?.get()?;
    if access != RadioAccessStatus::Allowed {
        return Err(windows::core::Error::new(
            windows::Win32::Foundation::E_ACCESSDENIED,
            format!("Windows answered {:?} to the radio access request", access.0),
        ));
    }
    let list = Radio::GetRadiosAsync()?.get()?;
    let mut radios: Vec<(Which, Radio)> = Vec::new();
    for r in list {
        if let Some(w) = kind(&r) {
            let t = tx.clone();
            let _ = r.StateChanged(&TypedEventHandler::new(move |_, _| {
                let _ = t.send(Cmd::Refresh);
                Ok(())
            }));
            radios.push((w, r));
        }
    }
    let mut last = snapshot(&radios);
    post_box(WM_APP_RADIO, last);
    for cmd in rx {
        if let Cmd::Toggle(w) = cmd {
            let on = last.get(w).unwrap_or(false);
            let target = if on { RadioState::Off } else { RadioState::On };
            for (_, r) in radios.iter().filter(|(k, _)| *k == w) {
                let _ = r.SetStateAsync(target).and_then(|op| op.get());
            }
        }
        let s = snapshot(&radios);
        if s != last {
            last = s;
            post_box(WM_APP_RADIO, s);
        }
    }
    Ok(())
}
