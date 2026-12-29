//! The native taskbar: hidden while NimbleBar runs,
//! never removed. Explorer keeps running, so Start, Win+X, notifications and
//! the desktop still work.
//!
//! "Native" means windows of class `Shell_TrayWnd` / `Shell_SecondaryTrayWnd`
//! that belong to **another** process: NimbleBar owns a
//! `Shell_TrayWnd` of its own (the tray takeover) and must never hide or
//! forward to that one.

use super::util::{from_wide, wide};
use windows::core::{BOOL, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    from_wide(&buf[..n.max(0) as usize])
}

pub fn pid_of(h: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

pub fn is_native_tray(h: HWND) -> bool {
    let c = class_of(h);
    (c == "Shell_TrayWnd" || c == "Shell_SecondaryTrayWnd") && pid_of(h) != unsafe { GetCurrentProcessId() }
}

unsafe extern "system" fn collect(h: HWND, lp: LPARAM) -> BOOL {
    let out = unsafe { &mut *(lp.0 as *mut Vec<HWND>) };
    if is_native_tray(h) {
        out.push(h);
    }
    BOOL(1)
}

/// Every native taskbar window: the primary first, then secondaries.
pub fn tray_windows() -> Vec<HWND> {
    let mut v: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut v as *mut _ as isize));
    }
    v.sort_by_key(|h| class_of(*h) != "Shell_TrayWnd");
    v
}

/// Explorer's primary `Shell_TrayWnd`, skipping NimbleBar's own.
pub fn primary() -> Option<HWND> {
    tray_windows().into_iter().find(|h| class_of(*h) == "Shell_TrayWnd")
}

pub fn hide_all() {
    for h in tray_windows() {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
    }
}

pub fn restore_all() {
    for h in tray_windows() {
        unsafe {
            let _ = ShowWindow(h, SW_SHOWNA);
        }
    }
}

/// `RegisterWindowMessage("TaskbarCreated")`: Explorer broadcasts it when its
/// taskbar is (re)created, and every tray app re-adds its icons on it.
pub fn taskbar_created_msg() -> u32 {
    let w = wide("TaskbarCreated");
    unsafe { RegisterWindowMessageW(PCWSTR(w.as_ptr())) }
}

/// Ask every tray app to re-add its icons to whichever `Shell_TrayWnd` is
/// found first, and every open window to say its badge and progress again.
pub fn broadcast_taskbar_created() {
    // What a taskbar posts to a window once it has made its button.
    unsafe extern "system" fn button_made(h: HWND, lp: LPARAM) -> BOOL {
        unsafe {
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
            let button = ex & WS_EX_APPWINDOW.0 != 0 || (!owned && ex & WS_EX_TOOLWINDOW.0 == 0);
            if button && IsWindowVisible(h).as_bool() && pid_of(h) != GetCurrentProcessId() {
                let _ = PostMessageW(Some(h), lp.0 as u32, WPARAM(0), LPARAM(0));
            }
        }
        BOOL(1)
    }
    let made = wide("TaskbarButtonCreated");
    unsafe {
        let _ = EnumWindows(Some(button_made), LPARAM(RegisterWindowMessageW(PCWSTR(made.as_ptr())) as isize));
        let _ = SendNotifyMessageW(HWND_BROADCAST, taskbar_created_msg(), Default::default(), Default::default());
    }
}
