//! Camera and microphone in use. Windows
//! records each app's use of the camera under the user's
//! `CapabilityAccessManager\ConsentStore\webcam` key, and of the
//! microphone under `...\microphone`: an app has it while its `LastUsedTimeStart` is set and its
//! `LastUsedTimeStop` is 0. A worker waits on a registry change
//! notification for that key and everything under it (no polling) and
//! tells the bar when the answer changes.

use super::util::{bar, WM_APP_CAMERA};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, WPARAM};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

const KEYS: [&str; 2] = [
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam",
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone",
];

/// The camera, and the microphone.
pub const CAMERA: usize = 0;
pub const MICROPHONE: usize = 1;

/// Watch `which` (`CAMERA` or `MICROPHONE`); the bar hears of each change
/// as `WM_APP_CAMERA` with `which` in the LPARAM.
pub fn start(which: usize) {
    let _ = std::thread::Builder::new()
        .name(if which == CAMERA { "camera" } else { "microphone" }.into())
        .stack_size(128 * 1024)
        .spawn(move || {
            let path: Vec<u16> = KEYS[which.min(1)].encode_utf16().chain(Some(0)).collect();
            let mut key = HKEY::default();
            if unsafe {
                RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), Some(0), KEY_READ | KEY_NOTIFY, &mut key)
            } != ERROR_SUCCESS
            {
                return;
            }
            let Ok(event) = (unsafe { CreateEventW(None, false, false, PCWSTR::null()) }) else { return };
            let mut last = None;
            loop {
                // Ask first, then read, so a change between the two isn't missed.
                let asked = unsafe {
                    RegNotifyChangeKeyValue(
                        key,
                        true,
                        REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME,
                        Some(event),
                        true,
                    )
                };
                let now = in_use(key);
                if last != Some(now) {
                    last = Some(now);
                    unsafe {
                        let _ = PostMessageW(Some(bar()), WM_APP_CAMERA, WPARAM(now as usize), LPARAM(which as isize));
                    }
                }
                if asked != ERROR_SUCCESS {
                    return;
                }
                unsafe { WaitForSingleObject(event, INFINITE) };
            }
        });
}

/// Whether any app under `key` (and its `NonPackaged` subkey, for desktop
/// apps) has the camera now.
fn in_use(key: HKEY) -> bool {
    subkeys(key).into_iter().any(|name| {
        let Some(sub) = open(key, &name) else { return false };
        let busy = if name.eq_ignore_ascii_case("NonPackaged") {
            subkeys(sub).into_iter().any(|n| {
                let Some(app) = open(sub, &n) else { return false };
                let b = using(app);
                close(app);
                b
            })
        } else {
            using(sub)
        };
        close(sub);
        busy
    })
}

/// One app's key: started and not stopped.
fn using(k: HKEY) -> bool {
    qword(k, "LastUsedTimeStart").unwrap_or(0) != 0 && qword(k, "LastUsedTimeStop") == Some(0)
}

fn close(k: HKEY) {
    unsafe {
        let _ = RegCloseKey(k);
    }
}

fn open(parent: HKEY, name: &str) -> Option<HKEY> {
    let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    let mut k = HKEY::default();
    (unsafe { RegOpenKeyExW(parent, PCWSTR(w.as_ptr()), Some(0), KEY_READ, &mut k) } == ERROR_SUCCESS).then_some(k)
}

fn subkeys(k: HKEY) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    loop {
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        if unsafe { RegEnumKeyExW(k, i, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None) }
            != ERROR_SUCCESS
        {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
        i += 1;
    }
    out
}

fn qword(k: HKEY, name: &str) -> Option<u64> {
    let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    let mut v = 0u64;
    let mut size = 8u32;
    let ok = unsafe {
        RegQueryValueExW(k, PCWSTR(w.as_ptr()), None, None, Some(&mut v as *mut u64 as *mut u8), Some(&mut size))
    } == ERROR_SUCCESS;
    ok.then_some(v)
}
