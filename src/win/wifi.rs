//! Wi-Fi networks for the panel, through Windows' Native
//! Wi-Fi API on a worker that blocks on a channel. While the panel is open,
//! Windows' own notifications (a scan finished, connected, disconnected)
//! wake it to read the list again; with the panel closed it listens to
//! nothing, so Windows' background scans cost NimbleBar nothing. No timer.
//!
//! A saved network connects by its profile. A new one with no password, or
//! one that takes only a password, gets a profile made for it
//! (`crate::wifi`), which Windows stores, encrypts and connects by; if that fails, the profile is
//! deleted again. While a connection is being made the notifications stay on
//! even with the panel closed, for a minute at most.

use super::util::{post_box, WM_APP_RUN, WM_APP_WIFI};
use crate::wifi::{self, Lock, Profile, Seen, Why};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::NetworkManagement::WiFi::*;

/// How long a connection may take before the panel says it failed.
const PATIENCE: Duration = Duration::from_secs(60);
/// How long Windows may take, after an attempt failed, to say whether that
/// was the last one.
const AFTER_FAILURE: Duration = Duration::from_secs(5);

pub enum Cmd {
    /// Listen to Windows' Wi-Fi notifications (the panel opened) or stop.
    Watch(bool),
    /// Ask the adapter to scan; Windows says when it's done.
    Scan,
    Read,
    /// Connect to a saved network, by its profile and how it's locked.
    Connect(String, Lock),
    /// Join a new network: its name, and its profile without that name's
    /// number, which is only known here.
    Join(New),
    Disconnect,
    /// Delete a saved network's profile.
    Forget(String),
    /// Windows on a connection attempt.
    Heard(Heard),
}

pub struct New {
    pub ssid: String,
    pub raw: Vec<u8>,
    pub lock: Lock,
    pub secret: wifi::Secret,
}

pub struct Heard {
    profile: String,
    reason: u32,
    /// Windows has finished; otherwise it may try again.
    done: bool,
}

/// A connection being made.
struct Attempt {
    /// What the panel calls it.
    name: String,
    profile: String,
    lock: Lock,
    /// The profile was made for this attempt.
    new: bool,
    until: Instant,
    /// The reason the last try gave.
    reason: u32,
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<Cmd>,
}

impl Handle {
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
}

/// The worker's channel, for Windows' notification callback.
static NOTIFY: OnceLock<Mutex<Sender<Cmd>>> = OnceLock::new();

unsafe extern "system" fn on_notify(data: *mut L2_NOTIFICATION_DATA, _: *mut core::ffi::c_void) {
    let Some(d) = (unsafe { data.as_ref() }) else { return };
    if d.NotificationSource != WLAN_NOTIFICATION_SOURCE_ACM {
        return;
    }
    let code = WLAN_NOTIFICATION_ACM(d.NotificationCode as i32);
    let read = [
        wlan_notification_acm_scan_complete,
        wlan_notification_acm_scan_list_refresh,
        wlan_notification_acm_connection_complete,
        wlan_notification_acm_disconnected,
        wlan_notification_acm_interface_arrival,
        wlan_notification_acm_interface_removal,
    ];
    let Some(tx) = NOTIFY.get().and_then(|m| m.lock().ok()) else { return };
    let done = code == wlan_notification_acm_connection_complete;
    if (done || code == wlan_notification_acm_connection_attempt_fail)
        && d.dwDataSize as usize >= std::mem::size_of::<WLAN_CONNECTION_NOTIFICATION_DATA>()
        && !d.pData.is_null()
    {
        // SAFETY: not null and at least this large, both checked above; read
        // unaligned, as nothing promises its alignment.
        let c = unsafe { (d.pData as *const WLAN_CONNECTION_NOTIFICATION_DATA).read_unaligned() };
        let _ = tx.send(Cmd::Heard(Heard { profile: wide_str(&c.strProfileName), reason: c.wlanReasonCode, done }));
    }
    if read.contains(&code) {
        let _ = tx.send(Cmd::Read);
    }
}

unsafe fn listen(client: HANDLE, on: bool) {
    let src = if on { WLAN_NOTIFICATION_SOURCE_ACM } else { WLAN_NOTIFICATION_SOURCE_NONE };
    let cb: WLAN_NOTIFICATION_CALLBACK = if on { Some(on_notify) } else { None };
    unsafe {
        let _ = WlanRegisterNotification(client, src, true, cb, None, None, None);
    }
}

/// Tell the bar how joining `name` ended.
fn tell(name: String, end: Result<(), Why>) {
    #[cfg(test)]
    if let Some(tx) = tests::TOLD.get().and_then(|m| m.lock().ok()) {
        let _ = tx.send((name, end));
        return;
    }
    post_box::<Box<dyn FnOnce() + Send>>(
        WM_APP_RUN,
        Box::new(move || {
            super::with_app(|a| a.wifi_joined(name, end));
        }),
    );
}

pub fn start() -> Handle {
    let (tx, rx) = mpsc::channel::<Cmd>();
    let _ = NOTIFY.set(Mutex::new(tx.clone()));
    let _ = std::thread::Builder::new().name("wifi".into()).stack_size(256 * 1024).spawn(move || {
        let mut client = HANDLE::default();
        let mut version = 0u32;
        if unsafe { WlanOpenHandle(2, None, &mut version, &mut client) } != 0 {
            post_box(WM_APP_WIFI, wifi::State::default());
            return;
        }
        let (mut watched, mut listening) = (false, false);
        let mut attempt: Option<Attempt> = None;
        loop {
            // It sleeps until there is something to do; only a connection
            // being made has a time limit.
            let first = match &attempt {
                Some(a) => match rx.recv_timeout(a.until.saturating_duration_since(Instant::now())) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                },
                None => match rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => return,
                },
            };
            if first.is_none() {
                if let Some(a) = attempt.take() {
                    unsafe { failed(client, a) };
                }
            }
            let mut read = first.is_none();
            let cmds: Vec<Cmd> = first.into_iter().chain(rx.try_iter()).collect();
            for c in cmds {
                match c {
                    Cmd::Watch(on) => {
                        watched = on;
                        continue;
                    }
                    Cmd::Heard(h) => {
                        let Some(mut a) = attempt.take_if(|a| a.profile == h.profile) else { continue };
                        if h.reason == WLAN_REASON_CODE_SUCCESS {
                            if h.done {
                                tell(a.name, Ok(()));
                            } else {
                                attempt = Some(a);
                            }
                            continue;
                        }
                        // The last word may be a vaguer one than the try's.
                        if a.reason == 0 || !h.done {
                            a.reason = h.reason;
                        }
                        if h.done {
                            unsafe { failed(client, a) };
                        } else {
                            a.until = Instant::now() + AFTER_FAILURE;
                            attempt = Some(a);
                        }
                        continue;
                    }
                    _ => {}
                }
                let Some(itf) = (unsafe { interface(client) }) else {
                    if let Cmd::Join(New { ssid: name, .. }) | Cmd::Connect(name, _) = c {
                        tell(name, Err(Why::NoAnswer));
                    }
                    read = true;
                    continue;
                };
                match c {
                    Cmd::Watch(_) | Cmd::Heard(_) => {}
                    Cmd::Scan => unsafe {
                        let _ = WlanScan(client, &itf, None, None, None);
                        read = true;
                    },
                    Cmd::Read => read = true,
                    Cmd::Connect(..) | Cmd::Join(_) => {
                        // One at a time. A new network's profile that was
                        // still being tried goes: nobody saw it work.
                        if let Some(old) = attempt.take().filter(|a| a.new) {
                            unsafe { delete(client, &itf, &old.profile) };
                        }
                        // Before connecting, so that no answer is missed.
                        if !listening {
                            listening = true;
                            unsafe { listen(client, true) };
                        }
                        attempt = unsafe { begin(client, &itf, c) };
                    }
                    Cmd::Disconnect => unsafe {
                        let _ = WlanDisconnect(client, &itf, None);
                    },
                    Cmd::Forget(profile) => {
                        let code = unsafe { delete(client, &itf, &profile) };
                        if code != 0 {
                            tell(profile, Err(Why::Windows(said!("Windows wouldn't forget it"))));
                        }
                        read = true;
                    }
                }
            }
            let wanted = watched || attempt.is_some();
            if wanted != listening {
                listening = wanted;
                unsafe { listen(client, wanted) };
            }
            if read {
                post_box(WM_APP_WIFI, unsafe { state(client) });
            }
        }
    });
    let _ = tx.send(Cmd::Read);
    Handle { tx }
}

/// Start connecting. Failing at once is told at once.
unsafe fn begin(client: HANDLE, itf: &GUID, c: Cmd) -> Option<Attempt> {
    let until = Instant::now() + PATIENCE;
    let a = match c {
        Cmd::Connect(profile, lock) => Attempt { name: profile.clone(), profile, lock, new: false, until, reason: 0 },
        Cmd::Join(n) => {
            let profile = wifi::free_name(&n.ssid, &unsafe { profiles(client, itf) });
            // The password goes from `n` into the profile, and both are
            // overwritten at the end of this arm.
            let made =
                Profile::new(&profile, &n.raw, n.lock, &n.secret).ok_or_else(|| Why::Windows(String::new().into()));
            if let Err(why) = made.and_then(|p| unsafe { store(client, itf, &p, n.lock) }) {
                tell(n.ssid, Err(why));
                return None;
            }
            Attempt { name: n.ssid, profile, lock: n.lock, new: true, until, reason: 0 }
        }
        _ => return None,
    };
    if unsafe { connect(client, itf, &a.profile) } != 0 {
        unsafe { failed(client, a) };
        return None;
    }
    Some(a)
}

/// Give Windows a new profile, for everyone on this PC or, where that needs
/// an administrator, for this user. It never replaces one that is there.
unsafe fn store(client: HANDLE, itf: &GUID, p: &Profile, lock: Lock) -> Result<(), Why> {
    let mut code = 0;
    for flags in [0, WLAN_PROFILE_USER] {
        let mut reason = 0u32;
        code =
            unsafe { WlanSetProfile(client, itf, flags, PCWSTR(p.as_ptr()), PCWSTR::null(), false, None, &mut reason) };
        if code == 0 {
            return Ok(());
        }
        if reason != 0 {
            return Err(wifi::why(reason, lock, reason_words(reason)));
        }
        if code != ERROR_ACCESS_DENIED.0 {
            break;
        }
    }
    Err(Why::Windows(said!("Windows refused it (error {code})", code = code)))
}

unsafe fn delete(client: HANDLE, itf: &GUID, profile: &str) -> u32 {
    let name: Vec<u16> = profile.encode_utf16().chain(Some(0)).collect();
    unsafe { WlanDeleteProfile(client, itf, PCWSTR(name.as_ptr()), None) }
}

/// The attempt is over without a connection.
unsafe fn failed(client: HANDLE, a: Attempt) {
    if a.new {
        if let Some(itf) = unsafe { interface(client) } {
            unsafe { delete(client, &itf, &a.profile) };
        }
    }
    let why = if a.reason == 0 { Why::NoAnswer } else { wifi::why(a.reason, a.lock, reason_words(a.reason)) };
    tell(a.name, Err(why));
}

/// Windows' own words for a reason code, in the user's language.
fn reason_words(code: u32) -> String {
    let mut buf = [0u16; 512];
    // The `windows` crate declares the buffer as one that is only read.
    #[link(name = "wlanapi.dll", kind = "raw-dylib", modifiers = "+verbatim")]
    unsafe extern "system" {
        fn WlanReasonCodeToString(code: u32, len: u32, buf: *mut u16, reserved: *const core::ffi::c_void) -> u32;
    }
    unsafe {
        WlanReasonCodeToString(code, buf.len() as u32, buf.as_mut_ptr(), std::ptr::null());
    }
    wide_str(&buf)
}

/// The first Wi-Fi adapter.
unsafe fn interface(client: HANDLE) -> Option<GUID> {
    let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    if unsafe { WlanEnumInterfaces(client, None, &mut list) } != 0 || list.is_null() {
        return None;
    }
    let l = unsafe { &*list };
    let guid = (l.dwNumberOfItems > 0).then(|| l.InterfaceInfo[0].InterfaceGuid);
    unsafe { WlanFreeMemory(list as *const _) };
    guid
}

fn wide_str(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end])
}

unsafe fn state(client: HANDLE) -> wifi::State {
    let Some(itf) = (unsafe { interface(client) }) else { return wifi::State::default() };
    let mut seen = Vec::new();
    let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
    if unsafe { WlanGetAvailableNetworkList(client, &itf, 0, None, &mut list) } == 0 && !list.is_null() {
        // SAFETY: the call succeeded, so `list` holds `dwNumberOfItems` networks from
        // `Network` on. It is freed after the last use of them.
        let l = unsafe { &*list };
        let items = unsafe { std::slice::from_raw_parts(l.Network.as_ptr(), l.dwNumberOfItems as usize) };
        for n in items {
            let len = (n.dot11Ssid.uSSIDLength as usize).min(32);
            let ssid = String::from_utf8_lossy(&n.dot11Ssid.ucSSID[..len]).into_owned();
            let profile = wide_str(&n.strProfileName);
            seen.push(Seen {
                ssid,
                signal: n.wlanSignalQuality.min(100) as u8,
                secured: n.bSecurityEnabled.as_bool(),
                lock: lock(n),
                raw: n.dot11Ssid.ucSSID[..len].to_vec(),
                profile: (n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0 && !profile.is_empty())
                    .then_some(profile),
                connected: n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
            });
        }
        unsafe { WlanFreeMemory(list as *const _) };
    }
    wifi::build(seen, unsafe { profiles(client, &itf) })
}

/// What a network asks for, of what NimbleBar can give.
fn lock(n: &WLAN_AVAILABLE_NETWORK) -> Lock {
    if !n.bNetworkConnectable.as_bool() || n.dot11BssType != dot11_BSS_type_infrastructure {
        return Lock::Other;
    }
    match (n.dot11DefaultAuthAlgorithm, n.dot11DefaultCipherAlgorithm) {
        (DOT11_AUTH_ALGO_80211_OPEN, DOT11_CIPHER_ALGO_NONE) if !n.bSecurityEnabled.as_bool() => Lock::Open,
        (DOT11_AUTH_ALGO_80211_OPEN, c)
            if [DOT11_CIPHER_ALGO_WEP, DOT11_CIPHER_ALGO_WEP40, DOT11_CIPHER_ALGO_WEP104].contains(&c) =>
        {
            Lock::Wep
        }
        (DOT11_AUTH_ALGO_WPA_PSK, DOT11_CIPHER_ALGO_TKIP) => Lock::WpaTkip,
        (DOT11_AUTH_ALGO_WPA_PSK, DOT11_CIPHER_ALGO_CCMP) => Lock::WpaAes,
        (DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_TKIP) => Lock::Wpa2Tkip,
        (DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_CCMP) => Lock::Wpa2,
        (DOT11_AUTH_ALGO_WPA3_SAE, DOT11_CIPHER_ALGO_CCMP) => Lock::Wpa3,
        _ => Lock::Other,
    }
}

/// The names of the saved networks.
unsafe fn profiles(client: HANDLE, itf: &GUID) -> Vec<String> {
    let mut profiles = Vec::new();
    let mut plist: *mut WLAN_PROFILE_INFO_LIST = std::ptr::null_mut();
    if unsafe { WlanGetProfileList(client, itf, None, &mut plist) } == 0 && !plist.is_null() {
        // SAFETY: the call succeeded, so `plist` holds `dwNumberOfItems` profiles
        // from `ProfileInfo` on. It is freed after the last use of them.
        let l = unsafe { &*plist };
        let items = unsafe { std::slice::from_raw_parts(l.ProfileInfo.as_ptr(), l.dwNumberOfItems as usize) };
        profiles.extend(items.iter().map(|p| wide_str(&p.strProfileName)).filter(|p| !p.is_empty()));
        unsafe { WlanFreeMemory(plist as *const _) };
    }
    profiles
}

unsafe fn connect(client: HANDLE, itf: &GUID, profile: &str) -> u32 {
    let name: Vec<u16> = profile.encode_utf16().chain(Some(0)).collect();
    let params = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: PCWSTR(name.as_ptr()),
        pDot11Ssid: std::ptr::null_mut(),
        pDesiredBssidList: std::ptr::null_mut(),
        dot11BssType: dot11_BSS_type_any,
        dwFlags: 0,
    };
    unsafe { WlanConnect(client, itf, &params, None) }
}

/// A handle whose commands a test reads, with no worker behind it.
#[cfg(test)]
pub fn pretend() -> (Handle, mpsc::Receiver<Cmd>) {
    let (tx, rx) = mpsc::channel();
    (Handle { tx }, rx)
}

#[cfg(test)]
mod tests {
    use super::*;

    type End = (String, Result<(), Why>);
    /// Where `tell` reports while the test below runs.
    pub static TOLD: OnceLock<Mutex<Sender<End>>> = OnceLock::new();

    /// Joins the network this PC is on as if it were a new one, with a
    /// password that can't be right, then goes back by the saved profile.
    /// It interrupts the connection for some seconds, so it runs only when
    /// asked for: `cargo test --lib a_new_network -- --ignored`.
    #[test]
    #[ignore = "interrupts this PC's Wi-Fi"]
    fn a_new_network_with_a_wrong_password_leaves_nothing_behind() {
        let mut client = HANDLE::default();
        let mut version = 0u32;
        assert_eq!(unsafe { WlanOpenHandle(2, None, &mut version, &mut client) }, 0);
        let itf = unsafe { interface(client) }.expect("no Wi-Fi adapter");
        let before = unsafe { profiles(client, &itf) };
        let on = unsafe { state(client) }.networks.into_iter().find(|n| n.connected).expect("not on Wi-Fi");
        let (saved, lock) = (on.profile.clone().expect("no saved profile"), on.lock);
        assert!(lock.asks(), "needs a network with a password");

        let (tx, told) = mpsc::channel();
        assert!(TOLD.set(Mutex::new(tx)).is_ok());
        let wifi = start();
        let mut secret = wifi::Secret::default();
        for c in "not-the-password".encode_utf16() {
            secret.push(c);
        }
        let from = Instant::now();
        wifi.send(Cmd::Join(New { ssid: on.ssid.clone(), raw: on.raw.clone(), lock, secret }));
        let wrong = told.recv_timeout(PATIENCE + Duration::from_secs(15));
        println!("joined with a wrong password: {wrong:?} after {:?}", from.elapsed());
        std::thread::sleep(Duration::from_secs(1));
        let after = unsafe { profiles(client, &itf) };

        // Back first, whatever came of it.
        let from = Instant::now();
        wifi.send(Cmd::Connect(saved.clone(), lock));
        let back = told.recv_timeout(PATIENCE + Duration::from_secs(15));
        println!("back on the saved network: {back:?} after {:?}", from.elapsed());

        assert_eq!(after, before, "a profile was left behind");
        let (name, end) = wrong.expect("no answer about the wrong password");
        assert_eq!(name, on.ssid);
        assert!(end.unwrap_err().about_password(), "it doesn't ask for the password again");
        assert_eq!(back.expect("no answer about going back"), (saved, Ok(())));
    }
}
