//! "Start with Windows": NimbleBar's own value under the current user's
//! `Run` key, as most apps do it, so no admin rights and nothing to clean
//! up but that value. The settings window reads it when it opens and
//! writes it on Save; it isn't kept in `nimblebar.ini`.

use super::util::wide;
use windows::core::PCWSTR;
use windows::Win32::System::Registry::*;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "NimbleBar";

fn exe() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Whether NimbleBar starts with Windows from this exe.
pub fn is_on() -> bool {
    let (k, n) = (wide(RUN), wide(NAME));
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(k.as_ptr()),
            PCWSTR(n.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    if r.is_err() {
        return false;
    }
    let v = super::util::from_wide(&buf);
    v.trim().trim_matches('"').eq_ignore_ascii_case(&exe())
}

pub fn set(on: bool) -> bool {
    let (k, n) = (wide(RUN), wide(NAME));
    unsafe {
        if on {
            let v = wide(&format!("\"{}\"", exe()));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(k.as_ptr()),
                PCWSTR(n.as_ptr()),
                REG_SZ.0,
                Some(v.as_ptr() as *const _),
                (v.len() * 2) as u32,
            )
            .is_ok()
        } else {
            let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()));
            r.is_ok() || r == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND
        }
    }
}
